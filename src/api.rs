//! A REST API for other apps and scripts on this Mac. It's off until someone turns it on, answers only on
//! this Mac, and wants a key with every call. It can read, and if allowed archive, snooze and leave
//! drafts. Like agents, it has no way to send or delete.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use rune::Tx;
use serde_json::{Value, json};

use crate::app::{App, now};

/// Where it answers. Fixed, so what's written for it goes on working.
pub const PORT: u16 = 47_810;
const SERVICE: &str = "app.letters.api";
const WHO: &str = "key";
const HEADS: usize = 16 << 10;
const LONGEST: usize = 1 << 20;
/// How many calls are answered at once.
const MOST: usize = 8;
const PATIENCE: Duration = Duration::from_secs(20);
/// Asking the same again within this many seconds isn't written down again.
const AGAIN: i64 = 600;

#[derive(Default)]
pub struct Api {
    pub on: bool,
    /// Whether it may archive, snooze and leave drafts.
    pub acts: bool,
    pub trouble: Option<String>,
    key: String,
    running: Option<Arc<AtomicBool>>,
    said: std::collections::HashMap<String, i64>,
}

/// One call, as it came.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Call {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    heads: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Call {
    fn head(&self, name: &str) -> Option<&str> {
        self.heads.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn of(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

type Reply = (u16, Value);

fn wrong(code: u16, why: &str) -> Reply {
    (code, json!({"error": why}))
}

/// Reads a call. Gives what to answer when it isn't one.
pub fn read(from: &mut impl Read) -> Result<Call, Reply> {
    let bad = || wrong(400, "That isn’t a request Letters can read.");
    let mut all = Vec::new();
    let mut part = [0; 4096];
    let end = loop {
        if let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if all.len() > HEADS {
            return Err(wrong(431, "The headers are too long."));
        }
        match from.read(&mut part) {
            Ok(n) if n > 0 => all.extend(&part[..n]),
            _ => return Err(bad()),
        }
    };
    let head = std::str::from_utf8(&all[..end]).map_err(|_| bad())?;
    let mut lines = head.split("\r\n");
    let first: Vec<&str> = lines.next().unwrap_or_default().split(' ').collect();
    let [method, target, version] = first[..] else { return Err(bad()) };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Err(bad());
    }
    let mut heads = Vec::new();
    for l in lines {
        let (n, v) = l.split_once(':').ok_or_else(bad)?;
        // Two lengths, or a space before the colon, are ways to have a call read as something else.
        let n = n.to_ascii_lowercase();
        if n.trim() != n || (matches!(n.as_str(), "content-length" | "host" | "authorization") && heads.iter().any(|(h, _): &(String, String)| *h == n)) {
            return Err(bad());
        }
        heads.push((n, v.trim().to_string()));
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let plain = |s: &str| crate::reach::unescaped(&s.replace('+', " "));
    let query = query.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').unwrap_or((p, "true"))).map(|(k, v)| (plain(k), plain(v))).collect();
    let mut call = Call { method: method.into(), path: path.trim_end_matches('/').into(), query, heads, body: all[end + 4..].to_vec() };
    if call.head("transfer-encoding").is_some() {
        return Err(wrong(411, "Say how long the body is with Content-Length."));
    }
    let long = match call.head("content-length") {
        Some(n) => n.parse::<usize>().map_err(|_| bad())?,
        None => 0,
    };
    if long > LONGEST {
        return Err(wrong(413, "That’s longer than Letters takes."));
    }
    while call.body.len() < long {
        match from.read(&mut part) {
            Ok(n) if n > 0 => call.body.extend(&part[..n]),
            _ => return Err(bad()),
        }
    }
    call.body.truncate(long);
    Ok(call)
}

/// Whether two keys are the same, taking as long either way.
fn same(a: &str, b: &str) -> bool {
    let of = |s: &str| ring::digest::digest(&ring::digest::SHA256, s.as_bytes());
    let (a, b) = (of(a), of(b));
    a.as_ref().iter().zip(b.as_ref()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// Whether a call may be answered at all. A web page in a browser on this Mac can reach this address too,
/// so one that comes from a page, or by another name for this Mac, is turned away before its key is read.
fn let_in(call: &Call, key: &str, port: u16) -> Result<(), Reply> {
    let host = call.head("host").unwrap_or_default();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return Err(wrong(403, "Letters answers only at its own address on this Mac."));
    }
    if call.head("origin").is_some() || call.head("sec-fetch-site").is_some_and(|s| s != "none") {
        return Err(wrong(403, "Letters doesn’t answer web pages."));
    }
    let given = call.head("authorization").and_then(|a| a.strip_prefix("Bearer ")).unwrap_or_default();
    if key.is_empty() || !same(given.trim(), key) {
        return Err(wrong(401, "Send your key: Authorization: Bearer letters_…"));
    }
    Ok(())
}

/// What a call asks the app for, and whether that changes something.
pub fn route(call: &Call) -> Result<(&'static str, Value, bool), Reply> {
    let parts: Vec<&str> = call.path.trim_start_matches('/').split('/').collect();
    let ["v1", rest @ ..] = &parts[..] else { return Err(wrong(404, "Everything is under /v1. GET /v1 lists it.")) };
    let body = || -> Result<Value, Reply> {
        let v: Value = serde_json::from_slice(&call.body).map_err(|_| wrong(400, "The body has to be JSON."))?;
        v.is_object().then_some(v).ok_or_else(|| wrong(400, "The body has to be a JSON object."))
    };
    let only = |how: &str| wrong(405, &format!("That takes {how}. Letters’ API can’t send or delete mail."));
    match (call.method.as_str(), rest) {
        ("GET", []) => Ok(("about", Value::Null, false)),
        ("GET", ["accounts" | "senders"]) => Ok(("list_senders", json!({}), false)),
        ("GET", ["messages" | "search"]) => {
            let mut v = json!({});
            for k in ["query", "sender", "account"] {
                if let Some(s) = call.of(k) {
                    v[k] = json!(s);
                }
            }
            if let Some(u) = call.of("unread") {
                v["unread"] = json!(matches!(u, "true" | "1" | "yes"));
            }
            if let Some(n) = call.of("offset") {
                v["offset"] = json!(n.parse::<u64>().map_err(|_| wrong(400, "`offset` has to be a number."))?);
            }
            if rest[0] == "search" {
                return Ok(("search_mail", json!({"query": v["query"], "offset": v["offset"].as_u64().unwrap_or(0)}), false));
            }
            Ok(("list_messages", v, false))
        }
        ("GET", ["messages", id]) => Ok(("read_message", json!({"id": id}), false)),
        ("GET", ["messages", id, "conversation"]) => Ok(("read_conversation", json!({"id": id}), false)),
        ("POST", ["messages", "read"]) => Ok(("mark_read", body()?, true)),
        ("GET", ["checklists"]) => Ok(("list_checklists", json!({}), false)),
        ("GET", ["packages"]) => Ok(("list_packages", json!({}), false)),
        ("GET", ["bills"]) => Ok(("list_bills", json!({}), false)),
        ("POST", ["messages", "archive"]) => Ok(("archive", body()?, true)),
        ("POST", ["messages", "unarchive"]) => Ok(("unarchive", body()?, true)),
        ("POST", ["messages", id, does @ ("snooze" | "pin")]) => {
            let mut v = body()?;
            v["id"] = json!(id);
            Ok((if *does == "pin" { "pin" } else { "snooze" }, v, true))
        }
        ("POST", ["drafts"]) => Ok(("draft", body()?, true)),
        (_, [] | ["accounts" | "senders" | "messages" | "search" | "checklists" | "packages" | "bills"] | ["messages", _] | ["messages", _, "conversation"]) => Err(only("GET")),
        (_, ["drafts"] | ["messages", _, "snooze" | "pin"]) => Err(only("POST")),
        _ => Err(wrong(404, "There’s nothing at that address. GET /v1 lists what there is.")),
    }
}

/// Every address, for GET /v1, the page in Letters and the help.
pub const PLACES: [(&str, &str, &str); 15] = [
    ("GET", "/v1/accounts", "Your accounts, and who has mail waiting"),
    ("GET", "/v1/messages", "The inbox, 100 at a time. Add query, sender, account, unread or offset"),
    ("GET", "/v1/search", "All kept mail, archived too, by query"),
    ("GET", "/v1/messages/{id}", "One message’s text"),
    ("GET", "/v1/messages/{id}/conversation", "Every message in its conversation"),
    ("GET", "/v1/checklists", "Your checklists and what’s left on each"),
    ("GET", "/v1/packages", "Packages, and when each arrives"),
    ("GET", "/v1/bills", "Bills with what’s due and when"),
    ("POST", "/v1/messages/archive", "Archives {\"ids\": [\"…\"]}"),
    ("POST", "/v1/messages/unarchive", "Puts them back"),
    ("POST", "/v1/messages/read", "Marks them read, or unread with \"read\": false"),
    ("POST", "/v1/messages/{id}/pin", "Pins it, or not with {\"on\": false}"),
    ("POST", "/v1/messages/{id}/snooze", "Until {\"until\": seconds since 1970}"),
    ("POST", "/v1/drafts", "Leaves a draft: to, subject and body, or reply_to and body"),
    ("GET", "/v1", "This list"),
];

fn write(to: &mut impl Write, (code, v): &Reply) -> io::Result<()> {
    let name = match code {
        200 => "OK", 201 => "Created", 400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", 411 => "Length Required",
        413 => "Content Too Large", 423 => "Locked", 429 => "Too Many Requests", 431 => "Request Header Fields Too Large", _ => "Service Unavailable",
    };
    let body = serde_json::to_string_pretty(v).unwrap_or_default();
    write!(to, "HTTP/1.1 {code} {name}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}\n", body.len() + 1)?;
    to.flush()
}

/// Answers calls until it's told to stop.
fn serve(listener: &TcpListener, key: &str, stop: &AtomicBool, ask: &(impl Fn(Call) -> Reply + Clone + Send + 'static)) {
    let port = listener.local_addr().map_or(PORT, |a| a.port());
    let busy = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut s) = stream else { continue };
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        s.set_write_timeout(Some(Duration::from_secs(5))).ok();
        if busy.fetch_add(1, Ordering::Relaxed) >= MOST {
            busy.fetch_sub(1, Ordering::Relaxed);
            write(&mut s, &wrong(429, "Letters is answering as many calls as it can. Try again in a moment.")).ok();
            continue;
        }
        let (key, ask, busy) = (key.to_string(), ask.clone(), busy.clone());
        std::thread::spawn(move || {
            let reply = match read(&mut s) {
                Ok(call) => match let_in(&call, &key, port) {
                    Ok(()) => ask(call),
                    Err(no) => {
                        // Guessing a key takes long enough to be no use.
                        std::thread::sleep(Duration::from_millis(250));
                        no
                    }
                },
                Err(no) => no,
            };
            write(&mut s, &reply).ok();
            busy.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

fn new_key() -> Option<String> {
    use ring::rand::SecureRandom;
    let mut b = [0_u8; 32];
    ring::rand::SystemRandom::new().fill(&mut b).ok()?;
    Some(b.iter().fold("letters_".to_string(), |s, b| s + &format!("{b:02x}")))
}

impl App {
    /// Reads whether it's on, and starts it if so.
    pub fn wake_api(&mut self) {
        self.api.acts = self.store.setting("api acts").as_deref() == Some("on");
        if self.store.setting("api").as_deref() == Some("on") {
            self.start_api();
        }
    }

    fn api_key(&mut self) -> Option<String> {
        if self.api.key.is_empty() {
            let kept = self.creds.read_account(SERVICE, WHO).ok().flatten().map(|k| String::from_utf8_lossy(k.secret()).into_owned());
            self.api.key = match kept.filter(|k| k.len() > 40) {
                Some(k) => k,
                None => self.make_api_key()?,
            };
        }
        Some(self.api.key.clone())
    }

    fn make_api_key(&mut self) -> Option<String> {
        let k = new_key()?;
        self.creds.write_account(SERVICE, WHO, k.as_bytes()).ok()?;
        Some(k)
    }

    fn start_api(&mut self) {
        self.stop_api();
        self.api.trouble = None;
        let Some(key) = self.api_key() else {
            self.api.trouble = Some("The Keychain didn’t give Letters a key for it, so it’s off.".into());
            return;
        };
        self.api.on = true;
        let Some(handle) = self.handle.clone().filter(|_| !cfg!(test)) else { return };
        let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)) {
            Ok(l) => l,
            Err(e) => {
                self.api.on = false;
                self.api.trouble = Some(if e.kind() == io::ErrorKind::AddrInUse { format!("Another app is using port {PORT}, so it’s off.") } else { format!("It didn’t start: {e}") });
                return;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.api.running = Some(stop.clone());
        std::thread::spawn(move || serve(&listener, &key, &stop, &move |call: Call| {
            let (send, reply) = mpsc::channel();
            handle.update(move |app, tx| {
                send.send(app.api_asks(&call, tx)).ok();
            });
            reply.recv_timeout(PATIENCE).unwrap_or_else(|_| wrong(503, "Letters is busy. Try again."))
        }));
    }

    fn stop_api(&mut self) {
        self.api.on = false;
        if let Some(stop) = self.api.running.take() {
            stop.store(true, Ordering::Relaxed);
            // It waits for a call, so it's given one to notice by. The port has to be free before it's used again.
            TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, PORT)), Duration::from_millis(300)).ok();
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    pub fn turn_api(&mut self, on: bool) {
        if on { self.start_api() } else { self.stop_api() }
        self.store.set_setting("api", if self.api.on { "on" } else { "off" }).ok();
    }

    pub fn let_api_act(&mut self, on: bool) {
        self.api.acts = on;
        self.store.set_setting("api acts", if on { "on" } else { "off" }).ok();
    }

    /// Makes a new key, which ends what the old one could do.
    pub fn renew_api_key(&mut self) {
        match self.make_api_key() {
            Some(k) => {
                self.api.key = k;
                if self.api.on {
                    self.start_api();
                }
                self.say("The old key has stopped working. Copy the new one to what uses it");
            }
            None => self.say("The Keychain didn’t save a new key, so the old one still works"),
        }
    }

    pub fn copy_api_key(&mut self, tx: &mut Tx) {
        if let Some(k) = self.api_key() {
            tx.copy_secret(k, Duration::from_secs(120));
            self.say("Copied the key for two minutes. Anything with it can read your mail");
        }
    }

    /// Answers one call that has the key.
    pub fn api_asks(&mut self, call: &Call, tx: &mut Tx) -> Reply {
        if self.lock.on {
            return wrong(423, "Letters is locked. Unlock it first.");
        }
        let (what, args, acts) = match route(call) {
            Ok(all) => all,
            Err(no) => return no,
        };
        if acts && !self.api.acts {
            return wrong(403, "The API can only read. Let It Make Changes, on Letters’ Automation page, allows this.");
        }
        if what == "about" {
            return (200, json!({"name": "Letters", "version": crate::updates::VERSION, "can_change": self.api.acts, "places": PLACES.iter().map(|(m, p, a)| json!({"method": m, "path": p, "about": a})).collect::<Vec<_>>()}));
        }
        let agent = call.head("user-agent").and_then(|a| a.split(['/', ' ']).next()).filter(|a| !a.is_empty()).map_or_else(|| "API".to_string(), |a| format!("API, {a}"));
        // What asks every minute would push everything else off the list.
        let same = format!("{agent} {what} {args}");
        let quiet = !acts && self.api.said.get(&same).is_some_and(|at| now() - at < AGAIN);
        self.api.said.retain(|_, at| now() - *at < AGAIN);
        let done = if quiet { crate::agent::call(self, what, &args, tx) } else {
            self.api.said.insert(same, now());
            self.agent_asks(&agent, what, &args, tx)
        };
        match done {
            Ok(v) => (if what == "draft" { 201 } else { 200 }, v),
            Err(why) if why.starts_with("There’s no message") => wrong(404, &why),
            Err(why) => wrong(400, &why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(s: &str) -> Result<Call, Reply> {
        read(&mut s.replace('\n', "\r\n").as_bytes())
    }

    #[test]
    fn calls_are_read_whole_or_turned_away() {
        let c = call("GET /v1/messages?query=new+fence%21&unread HTTP/1.1\nHost: localhost:1\n\n").unwrap();
        assert_eq!((c.path.as_str(), c.of("query"), c.of("unread")), ("/v1/messages", Some("new fence!"), Some("true")));
        assert_eq!(call("POST /v1/drafts HTTP/1.1\nContent-Length: 2\n\n{}extra").unwrap().body, b"{}");
        for (s, code) in [("GET /v1 HTTP/1.1\nHost: a", 400), ("nonsense\n\n", 400), ("GET http://x/ HTTP/1.1\n\n", 400), ("POST / HTTP/1.1\nTransfer-Encoding: chunked\n\n", 411), ("POST / HTTP/1.1\nContent-Length: 99999999\n\n", 413),
            ("POST / HTTP/1.1\nContent-Length: 2\nContent-Length: 3\n\nabc", 400), ("POST / HTTP/1.1\nContent-Length: 9\n\nab", 400), ("GET / HTTP/1.1\nHost : a\n\n", 400)] {
            assert_eq!(call(s).unwrap_err().0, code, "{s}");
        }
        assert_eq!(read(&mut vec![b'a'; 90_000].as_slice()).unwrap_err().0, 431);
    }

    #[test]
    fn only_this_mac_with_the_key_gets_in_and_no_web_page() {
        let ok = "GET /v1 HTTP/1.1\nHost: 127.0.0.1:9\nAuthorization: Bearer letters_k\n\n";
        let no = |s: &str| let_in(&call(s).unwrap(), "letters_k", 9).unwrap_err().0;
        assert!(let_in(&call(ok).unwrap(), "letters_k", 9).is_ok());
        assert_eq!(no(&ok.replace("letters_k", "letters_j")), 401);
        assert_eq!(no("GET /v1 HTTP/1.1\nHost: 127.0.0.1:9\n\n"), 401);
        assert_eq!(no(&ok.replace("127.0.0.1:9", "evil.test:9")), 403, "a name pointed at this Mac");
        assert_eq!(no(&ok.replace("\n\n", "\nOrigin: https://evil.test\n\n")), 403);
        assert_eq!(no(&ok.replace("\n\n", "\nSec-Fetch-Site: cross-site\n\n")), 403);
        assert_eq!(let_in(&call(ok).unwrap(), "", 9).unwrap_err().0, 401, "with no key made, nothing gets in");
        assert!(new_key().unwrap().len() == 72 && new_key() != new_key());
    }

    #[test]
    fn every_place_listed_is_there_and_none_sends_or_deletes() {
        for (m, p, _) in PLACES {
            let c = call(&format!("{m} {} HTTP/1.1\nContent-Length: 2\n\n{{}}", p.replace("{id}", "5"))).unwrap();
            assert_eq!(route(&c).unwrap().2, m == "POST", "{p}");
        }
        for (s, code) in [("DELETE /v1/messages/5", 405), ("POST /v1/messages", 405), ("GET /v1/drafts", 405), ("POST /v1/messages/5/send", 404), ("GET /messages", 404), ("GET /", 404)] {
            assert_eq!(route(&call(&format!("{s} HTTP/1.1\n\n")).unwrap()).unwrap_err().0, code, "{s}");
        }
        assert_eq!(route(&call("POST /v1/drafts HTTP/1.1\nContent-Length: 2\n\n[]").unwrap()).unwrap_err().0, 400);
    }

    #[test]
    fn it_answers_over_a_real_connection_and_stops() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let told = stop.clone();
        let runs = std::thread::spawn(move || serve(&listener, "letters_k", &told, &|c: Call| (200, json!({"path": c.path}))));
        let ask = |key: &str| {
            let mut s = TcpStream::connect(at).unwrap();
            write!(s, "GET /v1/bills HTTP/1.1\r\nHost: localhost:{}\r\nAuthorization: Bearer {key}\r\n\r\n", at.port()).unwrap();
            let mut all = String::new();
            s.read_to_string(&mut all).unwrap();
            all
        };
        let good = ask("letters_k");
        assert!(good.starts_with("HTTP/1.1 200 OK\r\n") && good.contains("\"/v1/bills\"") && !good.to_lowercase().contains("access-control"), "{good}");
        assert!(ask("nope").starts_with("HTTP/1.1 401"));
        stop.store(true, Ordering::Relaxed);
        TcpStream::connect(at).ok();
        runs.join().unwrap();
    }
}
