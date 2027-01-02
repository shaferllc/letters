//! Signing in with Google, for accounts that can't have app passwords. Google asks the person in
//! their own browser, and what comes back is a key that only reads and sends mail. What's kept in
//! the Keychain in place of a password is that key and the client it was given to.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use ring::rand::SecureRandom;
use rune::{FileDialogOptions, Tx};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::App;
use crate::provider::Kind;
use crate::setup::Step;
use crate::sync::Login;

/// What a kept key starts with, so it can't be taken for a password.
const MARK: &str = "google-key ";
/// The one thing asked for: mail, over the same connections other mail apps use.
const SCOPE: &str = "https://mail.google.com/";
/// Where the client is kept in the Keychain, for adding the next account.
const SERVICE: &str = "app.letters.google-client";
const CLIENT: &str = "client";
/// Set once someone chooses a client of their own.
const OWN: &str = "google client own";
const PATIENCE: Duration = Duration::from_secs(600);

/// How Google knows Letters. A person makes their own, once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    pub secret: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Key {
    client: Client,
    refresh: String,
}

impl Key {
    fn read(kept: &str) -> Option<Self> {
        serde_json::from_str(kept.strip_prefix(MARK)?).ok()
    }

    fn keep(&self) -> String {
        format!("{MARK}{}", serde_json::to_string(self).unwrap_or_default())
    }
}

/// A kept key taken apart: what gets new ones, and the client it was given to.
pub fn parts(kept: &str) -> Option<(String, String, String)> {
    Key::read(kept).map(|k| (k.refresh, k.client.id, k.client.secret))
}

/// Whether what's kept for an account is a key from Google and not a password.
pub fn is_key(kept: &str) -> bool {
    kept.starts_with(MARK)
}

/// Reads the file Google gives for a client. Only the kind for desktop apps works.
pub fn client(file: &str) -> Result<Client, String> {
    let v: Value = serde_json::from_str(file).map_err(|_| "That isn’t the file from Google. It’s the one that Download JSON gives you.".to_string())?;
    let Some(v) = v.get("installed") else {
        return Err(if v.get("web").is_some() {
            "That client is for a website. Make another one, and choose Desktop app as its type.".into()
        } else {
            "That isn’t the file from Google. It’s the one that Download JSON gives you.".into()
        });
    };
    let part = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let c = Client { id: part("client_id"), secret: part("client_secret") };
    if c.id.ends_with(".apps.googleusercontent.com") { Ok(c) } else { Err("That file has no client in it. Download it again.".into()) }
}

/// The client that comes in the app, so whoever has Letters can sign in without making one. Google
/// counts a desktop app's client as something its users can see, not as a secret.
fn built_in() -> Option<Client> {
    let app = std::env::current_exe().ok()?.canonicalize().ok()?;
    let file = app.parent()?.parent()?.join("Resources/google-client.json");
    client(&std::fs::read_to_string(file).ok()?).ok()
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decode(s: &str) -> String {
    let mut out = Vec::new();
    let mut rest = s.as_bytes();
    while let Some((b, after)) = rest.split_first() {
        let hex = (*b == b'%').then(|| after.get(..2)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        (rest, _) = match hex {
            Some(h) => (&after[2..], out.push(h)),
            None => (after, out.push(if *b == b'+' { b' ' } else { *b })),
        };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form(parts: &[(&str, &str)]) -> String {
    parts.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}

/// Base64 the way web addresses take it.
fn webby(bytes: &[u8]) -> String {
    crate::smtp::base64(bytes).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

fn random() -> io::Result<String> {
    let mut b = [0; 32];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| io::Error::other("This Mac gave no random numbers."))?;
    Ok(webby(&b))
}

/// A question put to someone in their browser, and where the answer will come.
pub struct Asking {
    listener: TcpListener,
    client: Client,
    back: String,
    state: String,
    proof: String,
    pub url: String,
}

/// Gets ready to ask. The answer comes back to this Mac only, on a port of its own.
pub fn ask(client: Client, email: &str) -> io::Result<Asking> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let back = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    // The state shows that an answer is to this question. The proof shows that whoever trades the
    // answer for a key is who asked.
    let (state, proof) = (random()?, random()?);
    let sum = webby(ring::digest::digest(&ring::digest::SHA256, proof.as_bytes()).as_ref());
    let url = format!("https://accounts.google.com/o/oauth2/v2/auth?{}", form(&[
        ("client_id", &client.id), ("redirect_uri", &back), ("response_type", "code"), ("scope", SCOPE), ("state", &state),
        ("code_challenge", &sum), ("code_challenge_method", "S256"), ("login_hint", email), ("access_type", "offline"), ("prompt", "consent"),
    ]));
    Ok(Asking { listener, client, back, state, proof, url })
}

/// What a request from the browser says: the code, or why there's none. `None` for anything that
/// isn't an answer to this question.
fn answer(request: &str, state: &str) -> Option<Result<String, String>> {
    let path = request.lines().next()?.strip_prefix("GET ")?.split(' ').next()?;
    let parts: HashMap<&str, String> = path.split_once('?')?.1.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k, decode(v))).collect();
    if parts.get("state").map(String::as_str) != Some(state) {
        return None;
    }
    match (parts.get("code"), parts.get("error").map(String::as_str)) {
        (Some(code), _) => Some(Ok(code.clone())),
        (_, Some("access_denied")) => Some(Err("You didn’t allow it in the browser, so nothing was added.".into())),
        (_, Some("admin_policy_enforced")) => Some(Err(BLOCKED.into())),
        (_, Some(e)) => Some(Err(format!("Google said no: {e}."))),
        _ => None,
    }
}

const BLOCKED: &str = "The company that runs this account doesn’t allow it. Its Google administrator can allow Letters.";

fn show(mut s: &TcpStream, title: &str, words: &str) {
    let page = format!(
        "<!doctype html><meta charset=utf-8><meta name=color-scheme content=\"light dark\"><title>Letters</title>\
         <body style=\"font:16px/1.5 -apple-system,sans-serif;display:grid;place-content:center;height:90vh;text-align:center\"><h1 style=\"font-size:22px;margin:0\">{title}</h1><p>{words}</p>"
    );
    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).ok();
}

impl Asking {
    /// Waits for the answer and trades it for a key. `None` if someone gave up.
    pub fn wait(self, stop: &AtomicBool) -> Option<Result<String, String>> {
        self.listener.set_nonblocking(true).ok()?;
        let until = Instant::now() + PATIENCE;
        let code = loop {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            if Instant::now() > until {
                return Some(Err("No answer came from the browser. Try again.".into()));
            }
            let Ok((s, _)) = self.listener.accept() else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            s.set_nonblocking(false).ok();
            s.set_read_timeout(Some(Duration::from_secs(5))).ok();
            let mut b = [0; 8192];
            let n = (&s).read(&mut b).unwrap_or(0);
            match answer(&String::from_utf8_lossy(&b[..n]), &self.state) {
                Some(Ok(code)) => {
                    show(&s, "You can go back to Letters", "This page can be closed.");
                    break code;
                }
                Some(Err(why)) => {
                    show(&s, "Letters wasn’t added", "Go back to Letters to see why.");
                    return Some(Err(why));
                }
                // A browser also asks for things like an icon.
                None => {
                    write!(&s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok();
                }
            }
        };
        let said = trade(&[
            ("client_id", &self.client.id), ("client_secret", &self.client.secret), ("code", &code), ("code_verifier", &self.proof),
            ("grant_type", "authorization_code"), ("redirect_uri", &self.back),
        ]);
        Some(match said {
            Ok(v) => match v["refresh_token"].as_str() {
                Some(r) => {
                    keep_pass(r, &v);
                    Ok(Key { client: self.client, refresh: r.into() }.keep())
                }
                None => Err("Google didn’t give Letters a key to keep. Try again.".into()),
            },
            Err(Refusal::No(why)) => Err(format!("Google said no: {why}")),
            Err(Refusal::Lost(why)) => Err(why),
        })
    }
}

enum Refusal {
    /// Google understood and said no.
    No(String),
    Lost(String),
}

fn trade(parts: &[(&str, &str)]) -> Result<Value, Refusal> {
    let (code, body) = crate::tls::post("oauth2.googleapis.com", "/token", &form(parts)).map_err(|e| Refusal::Lost(e.to_string()))?;
    let v: Value = serde_json::from_slice(&body).unwrap_or_default();
    match code {
        200 => Ok(v),
        400..=499 if code != 429 => {
            let said = v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("no reason given");
            Err(Refusal::No(format!("{said} ({})", v["error"].as_str().unwrap_or_default())))
        }
        n => Err(Refusal::Lost(format!("Google’s sign-in isn’t answering ({n})."))),
    }
}

/// Passes that still work, by the key they came from. Each lasts about an hour.
fn passes() -> &'static Mutex<HashMap<String, (String, SystemTime)>> {
    static P: OnceLock<Mutex<HashMap<String, (String, SystemTime)>>> = OnceLock::new();
    P.get_or_init(Mutex::default)
}

fn keep_pass(refresh: &str, v: &Value) -> Option<String> {
    let pass = v["access_token"].as_str()?.to_string();
    // Clocks on the wall keep going while a Mac sleeps, so that's what this goes by.
    let ends = SystemTime::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(180));
    passes().lock().ok()?.insert(refresh.into(), (pass.clone(), ends));
    Some(pass)
}

/// What to give a mail server in place of a password: the words for its XOAUTH2 command.
/// The error says whether it was a refusal, which only signing in again puts right.
pub fn words(user: &str, kept: &str) -> Result<String, (bool, String)> {
    let key = Key::read(kept).ok_or((true, "Invalid key.".to_string()))?;
    if user.chars().any(char::is_control) {
        return Err((true, "Invalid address.".into()));
    }
    let held = passes().lock().ok().and_then(|p| p.get(&key.refresh).filter(|(_, ends)| *ends > SystemTime::now()).map(|(t, _)| t.clone()));
    let pass = match held {
        Some(p) => p,
        None => {
            let said = trade(&[("client_id", &key.client.id), ("client_secret", &key.client.secret), ("refresh_token", &key.refresh), ("grant_type", "refresh_token")]);
            let v = said.map_err(|e| match e {
                Refusal::No(why) => (true, format!("Invalid key: {why}")),
                Refusal::Lost(why) => (false, why),
            })?;
            keep_pass(&key.refresh, &v).ok_or((false, "Google’s answer made no sense.".to_string()))?
        }
    };
    Ok(crate::smtp::base64(format!("user={user}\x01auth=Bearer {pass}\x01\x01").as_bytes()))
}

/// Lets go of a pass a server wouldn't take, so the next try gets a new one.
pub fn drop_pass(kept: &str) {
    if let (Some(k), Ok(mut p)) = (Key::read(kept), passes().lock()) {
        p.remove(&k.refresh);
    }
}

/// Tells Google to stop honoring a key, once its account is gone from here.
pub fn hand_back(kept: &str) {
    let Some(k) = Key::read(kept) else { return };
    drop_pass(kept);
    if !cfg!(test) {
        std::thread::spawn(move || crate::tls::post("oauth2.googleapis.com", "/revoke", &form(&[("token", &k.refresh)])));
    }
}

/// A key with a pass already in hand, so tests never ask Google.
#[cfg(test)]
pub fn made_up(refresh: &str, pass: &str) -> String {
    keep_pass(refresh, &serde_json::json!({"access_token": pass, "expires_in": 3600}));
    Key { client: Client { id: "1.apps.googleusercontent.com".into(), secret: "s".into() }, refresh: refresh.into() }.keep()
}

impl App {
    /// Goes to signing in through the browser, or back to app passwords.
    pub fn use_browser(&mut self, on: bool, tx: &mut Tx) {
        self.stop_asking_google();
        self.setup.trouble = None;
        self.setup.browser = on;
        if on {
            tx.blur();
        } else {
            tx.focus("password", false);
        }
    }

    /// The client to sign in with: one someone chose themselves, or the one that comes in the app.
    pub fn read_client(&mut self) {
        let own = self.store.setting(OWN).is_some();
        if let Some(c) = built_in().filter(|_| !own) {
            self.setup.client = Some(c);
            return;
        }
        self.setup.client = self.creds.read_account(SERVICE, CLIENT).ok().flatten().and_then(|k| serde_json::from_slice(k.secret()).ok());
    }

    pub fn choose_client(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "The file from Google".into(), filters: vec![("JSON".into(), vec!["json".into()])], ..FileDialogOptions::default() };
        tx.open_file(options, |s: &mut Self, picked, _| {
            if let Ok(Some(p)) = picked {
                s.take_client(&std::fs::read_to_string(p).unwrap_or_default());
            }
        });
    }

    pub fn take_client(&mut self, file: &str) {
        match client(file) {
            Ok(c) => {
                self.setup.trouble = None;
                self.store.set_setting(OWN, "on").ok();
                if self.creds.write_account(SERVICE, CLIENT, &serde_json::to_vec(&c).unwrap_or_default()).is_err() {
                    self.setup.trouble = Some("The Keychain didn’t save that, so Letters will ask for the file again next time.".into());
                }
                self.setup.client = Some(c);
            }
            Err(why) => self.setup.trouble = Some(why),
        }
    }

    pub fn stop_asking_google(&mut self) {
        if let Some(stop) = self.setup.asking.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// Opens Google's sign-in in the browser and waits for what comes back.
    pub fn ask_google(&mut self, tx: &mut Tx) {
        if self.setup.asking.is_some() || self.setup.trying.is_some() || self.setup.step != Step::Password(Kind::Google) {
            return;
        }
        let (Some(c), email) = (self.setup.client.clone(), self.setup.address()) else { return };
        let asking = match ask(c, &email) {
            Ok(a) => a,
            Err(e) => {
                self.setup.trouble = Some(format!("Letters couldn’t get ready to sign in: {e}"));
                return;
            }
        };
        self.setup.trouble = None;
        self.setup_open(&asking.url, tx);
        let stop = Arc::new(AtomicBool::new(false));
        self.setup.asking = Some(stop.clone());
        if let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                let Some(said) = asking.wait(&stop) else { return };
                let shown = handle.clone();
                handle.update(move |app, _| app.google_said(&stop, &email, said));
                shown.activate("");
            });
        }
    }

    /// Takes in the answer, unless it's to a question that was dropped.
    pub fn google_said(&mut self, stop: &Arc<AtomicBool>, email: &str, said: Result<String, String>) {
        if !self.setup.asking.as_ref().is_some_and(|s| Arc::ptr_eq(s, stop)) {
            return;
        }
        self.setup.asking = None;
        match said {
            Ok(key) => self.try_signing_in(Login { email: email.into(), kind: Kind::Google, login: email.into(), password: key }),
            Err(why) => self.setup.trouble = Some(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_desktop_clients_file_will_do() {
        let c = client(r#"{"installed":{"client_id":"1-a.apps.googleusercontent.com","client_secret":"x"}}"#).unwrap();
        assert_eq!((c.id.as_str(), c.secret.as_str()), ("1-a.apps.googleusercontent.com", "x"));
        assert!(client(r#"{"web":{"client_id":"1"}}"#).unwrap_err().contains("Desktop app"));
        assert!(client("hello").is_err() && client("{}").is_err());
    }

    #[test]
    fn only_an_answer_to_this_question_counts() {
        let get = |p: &str| answer(&format!("GET {p} HTTP/1.1\r\nHost: x\r\n\r\n"), "S-1");
        assert_eq!(get("/?state=S-1&code=4%2F0A&scope=x"), Some(Ok("4/0A".into())));
        assert_eq!(get("/?state=other&code=4"), None);
        assert_eq!(get("/?code=4"), None);
        assert_eq!(get("/favicon.ico"), None);
        assert!(get("/?state=S-1&error=access_denied").unwrap().unwrap_err().contains("didn’t allow"));
        assert!(get("/?state=S-1&error=admin_policy_enforced").unwrap().unwrap_err().contains("administrator"));
    }

    #[test]
    fn the_question_asks_for_mail_only_and_the_answer_comes_back_here() {
        let a = ask(Client { id: "1.apps.googleusercontent.com".into(), secret: "hush".into() }, "tom@work.test").unwrap();
        assert!(a.url.starts_with("https://accounts.google.com/") && a.url.contains("scope=https%3A%2F%2Fmail.google.com%2F&") && a.url.contains("login_hint=tom%40work.test"));
        assert!(a.url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A") && a.url.contains("code_challenge_method=S256"));
        assert!(!a.url.contains("hush") && !a.url.contains(&a.proof), "nothing secret is in the address");
        assert!(a.proof.len() >= 43);
        // Someone who gives up isn't kept waiting.
        assert!(a.wait(&AtomicBool::new(true)).is_none());
    }

    #[test]
    fn a_browser_that_refuses_ends_the_wait() {
        let a = ask(Client { id: "1.apps.googleusercontent.com".into(), secret: String::new() }, "tom@work.test").unwrap();
        let (port, state) = (a.listener.local_addr().unwrap().port(), a.state.clone());
        let browser = std::thread::spawn(move || {
            let get = |p: &str| {
                let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET {p} HTTP/1.1\r\n\r\n").unwrap();
                let mut said = String::new();
                s.read_to_string(&mut said).unwrap();
                said
            };
            (get("/favicon.ico"), get(&format!("/?error=access_denied&state={state}")))
        });
        assert!(a.wait(&AtomicBool::new(false)).unwrap().is_err());
        let (icon, page) = browser.join().unwrap();
        assert!(icon.contains("404") && page.contains("wasn’t added"));
    }

    /// Needs the internet: Google has to understand the question well enough to refuse it.
    #[test]
    #[ignore = "asks Google"]
    fn google_refuses_a_key_it_never_gave() {
        let k = Key { client: Client { id: "1.apps.googleusercontent.com".into(), secret: "x".into() }, refresh: "never".into() }.keep();
        let (refused, why) = words("a@b.c", &k).unwrap_err();
        println!("{why}");
        assert!(refused && why.contains("invalid_"));
    }

    #[test]
    fn a_key_becomes_the_words_a_server_takes() {
        let k = made_up("r-words", "pass-1");
        assert!(is_key(&k) && !is_key("abcdefghijklmnop"));
        assert_eq!(words("a@b.c", &k).unwrap(), crate::smtp::base64(b"user=a@b.c\x01auth=Bearer pass-1\x01\x01"));
        assert!(words("a@b.c\x01auth=x", &k).is_err());
    }
}
