//! Setting up Letters on an iPhone or iPad from this Mac. The Mac shows a code that holds an address on the same Wi-Fi and
//! a key made for the occasion. The phone reads it, and the accounts go straight across, sealed with that key. The key
//! works once, for five minutes, and nothing goes through anyone else.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use rune::{Color, El, col, el, row, text};
use serde_json::{Value, json};

use crate::app::{App, plural};
use crate::pages::{button, soft};
use crate::provider::Kind;
use crate::theme::{Theme, font, leaded};

const LASTS: Duration = Duration::from_secs(300);
/// How many that don't have the key are heard before giving up.
const WRONG: usize = 6;
const HELLO: &str = "letters-setup 1 phone";
const ALL: &str = "letters-setup 1 mac";
const DONE: &str = "letters-setup 1 done";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    /// It has them, and someone's choosing there which to add.
    Sent(String),
    Done(String, usize),
    Failed(String),
}

pub struct Setup {
    pub state: State,
    /// The code, a row at a time.
    pub rows: Vec<Vec<bool>>,
    n: u64,
    stop: Arc<AtomicBool>,
    skipped: usize,
}

impl Drop for Setup {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn url64(b: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(c.get(1).copied().unwrap_or(0)) << 8 | u32::from(c.get(2).copied().unwrap_or(0));
        for i in 0..=c.len() {
            out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

fn cipher(key: &[u8; 32]) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("the key is the right length"))
}

fn seal(key: &[u8; 32], what: &str, words: &[u8]) -> io::Result<Vec<u8>> {
    let mut nonce = [0; 12];
    SystemRandom::new().fill(&mut nonce).map_err(|_| io::Error::other("no random numbers"))?;
    let mut body = words.to_vec();
    cipher(key).seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(what), &mut body).map_err(|_| io::Error::other("couldn’t seal it"))?;
    Ok([&nonce[..], &body].concat())
}

fn open(key: &[u8; 32], what: &str, sealed: &[u8]) -> Option<Vec<u8>> {
    let (nonce, body) = sealed.split_at_checked(12)?;
    let mut body = body.to_vec();
    let n = cipher(key).open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::from(what), &mut body).ok()?.len();
    body.truncate(n);
    Some(body)
}

fn send(to: &mut impl Write, sealed: &[u8]) -> io::Result<()> {
    to.write_all(&(sealed.len() as u32).to_be_bytes())?;
    to.write_all(sealed)?;
    to.flush()
}

fn hear(from: &mut impl Read, most: usize) -> io::Result<Vec<u8>> {
    let mut n = [0; 4];
    from.read_exact(&mut n)?;
    let n = u32::from_be_bytes(n) as usize;
    if n > most {
        return Err(io::Error::other("too long"));
    }
    let mut all = vec![0; n];
    from.read_exact(&mut all)?;
    Ok(all)
}

fn plain_name(v: &Value) -> String {
    let n: String = v["name"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(40).collect();
    if n.trim().is_empty() { "Your phone".into() } else { n.trim().into() }
}

/// Waits for the phone, and gives it everything once it's shown it has the key. Says how it's going as it goes.
fn serve(on: &TcpListener, key: &[u8; 32], all: &[u8], stop: &AtomicBool, lasts: Duration, tell: &dyn Fn(State)) {
    let until = Instant::now() + lasts;
    on.set_nonblocking(true).ok();
    let mut wrong = 0;
    while !stop.load(Ordering::Relaxed) {
        if Instant::now() > until {
            return tell(State::Failed("That code has run out. Make another when the phone’s ready.".into()));
        }
        let Ok((mut s, _)) = on.accept() else {
            std::thread::sleep(Duration::from_millis(120));
            continue;
        };
        s.set_nonblocking(false).ok();
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        s.set_write_timeout(Some(Duration::from_secs(20))).ok();
        // Whoever can't seal a hello doesn't have the key, and hears nothing at all.
        let Some(hello) = hear(&mut s, 4096).ok().and_then(|b| open(key, HELLO, &b)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
            wrong += 1;
            if wrong == WRONG {
                return tell(State::Failed("Something else kept answering, so this was stopped. Try again on a network you trust.".into()));
            }
            continue;
        };
        let name = plain_name(&hello);
        // From here the key is used up, whatever comes of it.
        return tell(match give(&mut s, key, all, &|| tell(State::Sent(name.clone())), until) {
            Ok(n) => State::Done(name, n),
            Err(_) => State::Failed(format!("{name} stopped before it was done. Make another code and try again.")),
        });
    }
}

fn give(s: &mut TcpStream, key: &[u8; 32], all: &[u8], sent: &dyn Fn(), until: Instant) -> io::Result<usize> {
    send(s, &seal(key, ALL, all)?)?;
    sent();
    s.set_read_timeout(Some(until.saturating_duration_since(Instant::now()).max(Duration::from_secs(60))))?;
    let done = open(key, DONE, &hear(s, 4096)?).ok_or_else(|| io::Error::other("not the phone"))?;
    Ok(serde_json::from_slice::<Value>(&done).ok().and_then(|v| v["added"].as_u64()).unwrap_or(0) as usize)
}

/// Where this Mac is on the network. Asking for a way out says which address goes out, and sends nothing.
fn here() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(a) if !a.is_loopback() && !a.is_unspecified() => Some(a),
        _ => None,
    }
}

/// Has macOS draw the code, as rows of dark and light.
fn code(words: &str) -> Option<Vec<Vec<bool>>> {
    use std::process::{Command, Stdio};
    let mut c = Command::new(crate::web::helper()?).arg("code").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    c.stdin.take()?.write_all(words.as_bytes()).ok()?;
    let out = c.wait_with_output().ok().filter(|o| o.status.success())?;
    let rows: Vec<Vec<bool>> = String::from_utf8(out.stdout).ok()?.lines().map(|l| l.bytes().map(|b| b == b'1').collect()).collect();
    (rows.len() > 20 && rows.iter().all(|r| r.len() == rows.len())).then_some(rows)
}

#[cfg(any(test, debug_assertions))]
pub fn sample() -> Setup {
    // A pattern to draw, which says nothing.
    let corner = |x: usize, y: usize| { let d = |a: usize| a.min(44 - a.min(44)); let (a, b) = (d(x), d(y)); (a < 7 && b < 7 && !(x > 37 && y > 37)).then(|| { let r = (a as i32 - 3).abs().max((b as i32 - 3).abs()); r != 2 }) };
    let rows = (0..45).map(|y| (0..45).map(|x| corner(x, y).unwrap_or((x * 7 + y * 13 + x * y) % 5 < 2)).collect()).collect();
    Setup { state: State::Waiting, rows, n: 0, stop: Arc::default(), skipped: 1 }
}

impl App {
    /// Everything the phone needs, and how many accounts can't go.
    fn for_phone(&self) -> (Value, usize) {
        let (mut accounts, mut skipped) = (Vec::new(), Vec::new());
        for a in self.in_sight() {
            let servers = match a.kind {
                Kind::Google => Some(("imap.gmail.com".to_string(), 993, "smtp.gmail.com".to_string(), 465)),
                Kind::Apple => Some(("imap.mail.me.com".into(), 993, "smtp.mail.me.com".into(), 587)),
                Kind::Other => crate::servers::of(&a.email).map(|s| (s.imap, s.imap_port, s.smtp, s.smtp_port)),
                // Only Proton's own app on this Mac can read it.
                Kind::Proton => None,
            };
            let (Some((imap, ip, smtp, sp)), Some(kept)) = (servers, self.password_of(a)) else {
                skipped.push(a.email.clone());
                continue;
            };
            let secret = match crate::google::parts(&kept) {
                Some((refresh, id, secret)) => json!({"type": "google", "refresh": refresh, "client_id": id, "client_secret": secret}),
                None => json!({"type": "password", "password": kept}),
            };
            let how = |port: u16| if matches!(port, 143 | 25 | 587 | 2525) { "starttls" } else { "tls" };
            accounts.push(json!({"email": a.email, "login": a.login, "kind": match a.kind { Kind::Google => "google", Kind::Apple => "apple", _ => "other" }, "name": self.my_name(&a.email), "signature": self.signature(&a.email), "secret": secret,
                "imap": {"host": imap, "port": ip, "security": how(ip)}, "smtp": {"host": smtp, "port": sp, "security": how(sp)}}));
        }
        let gate = self.store.gate().unwrap_or_default();
        let who = |yes: bool| gate.iter().filter(|e| e.allowed == yes).take(4000).map(|e| e.who.clone()).collect::<Vec<_>>();
        let placed: serde_json::Map<String, Value> = self.placed.iter().filter_map(|(a, w)| Some((a.clone(), json!(match w.as_str() { "tab-people" => "people", "tab-rest" => "other", _ => return None })))).collect();
        // Whoever is waiting to be let in here waits there too.
        let waiting: std::collections::BTreeSet<&str> = self.mail.iter().filter(|m| self.held.contains(&m.id)).map(|m| m.address.as_str()).collect();
        let n = skipped.len();
        (json!({"version": 1, "accounts": accounts, "allowed": who(true), "blocked": who(false), "waiting": waiting, "placed": placed, "sorted": self.sorted, "skipped": skipped}), n)
    }

    /// Asks for Touch ID or the Mac's password, and then shows the code.
    pub fn set_up_phone(&mut self) {
        let Some(handle) = self.handle.clone() else { return };
        self.phone = None;
        std::thread::spawn(move || {
            let yes = crate::lock::ask();
            handle.update(move |app, _| if yes { app.show_phone_code() } else { app.say("That wasn’t confirmed, so there’s no code") });
        });
    }

    fn show_phone_code(&mut self) {
        let Some(handle) = self.handle.clone() else { return };
        let mut key = [0_u8; 32];
        let on = SystemRandom::new().fill(&mut key).ok().and_then(|()| TcpListener::bind("0.0.0.0:0").ok());
        let (Some(on), Some(at)) = (on, here()) else { return self.say("This Mac isn’t on a network. Join the same Wi-Fi as the phone and try again") };
        let port = on.local_addr().map_or(0, |a| a.port());
        let words = format!("letters-setup://1/{}", url64(json!({"h": [at.to_string()], "p": port, "k": url64(&key)}).to_string().as_bytes()));
        let Some(rows) = code(&words) else { return self.say("The code couldn’t be drawn. Try again") };
        let (all, skipped) = self.for_phone();
        if all["accounts"].as_array().is_none_or(Vec::is_empty) {
            return self.say("There’s no account here that can go to a phone");
        }
        let all = all.to_string().into_bytes();
        self.phones += 1;
        let (n, stop) = (self.phones, Arc::new(AtomicBool::new(false)));
        self.phone = Some(Setup { state: State::Waiting, rows, n, stop: stop.clone(), skipped });
        std::thread::spawn(move || {
            serve(&on, &key, &all, &stop, LASTS, &|state| handle.update(move |app: &mut Self, _| if let Some(p) = app.phone.as_mut().filter(|p| p.n == n) {
                // It's been used, so there's nothing to show any more.
                p.rows.clear();
                p.state = state;
            }));
        });
    }
}

fn square(rows: &[Vec<bool>]) -> El {
    const WIDE: f32 = 232.0;
    let each = (WIDE / rows.len().max(1) as f32).floor().max(2.0);
    col().role("image").label("A code for the phone’s camera").test_id(crate::shy::PICTURE).px(16.0).py(16.0).radius(14.0).fill(Color::srgb(0xFFFFFF)).children(rows.iter().map(|r| {
        // Each run of one color is one box.
        let mut runs: Vec<(bool, usize)> = Vec::new();
        for b in r {
            match runs.last_mut() {
                Some((was, n)) if was == b => *n += 1,
                _ => runs.push((*b, 1)),
            }
        }
        row().children(runs.into_iter().map(|(dark, n)| el().size(each * n as f32, each).fill(Color::srgb(if dark { 0x000000 } else { 0xFFFFFF }))))
    }))
}

/// How it's going, or the way to begin.
pub fn part(app: &App, t: &Theme) -> El {
    let begin = |name: &str| button(t, "phone-begin", name, true).on_press(|s: &mut App| s.set_up_phone());
    let words = |title: &str, about: String| col().grow(1.0).min_w(0.0).gap(5.0)
        .child(text(title.to_string()).font(font(14.0, 650.0)).color(t.text).wrap().w_full()).child(text(about).font(leaded(12.5, 400.0, 18.0)).color(t.soft).wrap().w_full());
    let stop = |name: &str| button(t, "phone-stop", name, false).on_press(|s: &mut App| s.phone = None);
    let card = row().key("phone").w_full().px(16.0).py(14.0).gap(18.0).items_center();
    let Some(p) = &app.phone else {
        return card.child(words("Set up an iPhone or iPad", "Takes your mailboxes to Letters on a phone or tablet on the same Wi-Fi, so you don’t add them again there.".into())).child(begin("Set Up…"));
    };
    match &p.state {
        State::Waiting => card.items_start().child(square(&p.rows)).child(words("Point the phone at this", "On the phone, open Letters, press Bring My Mail From My Mac, and point it here. Keep this to yourself: for five minutes, whoever reads it gets your mailboxes. Your passwords go straight to the phone, sealed, and nowhere else.".into())
            .children((p.skipped > 0).then(|| soft(t, &format!("{} can’t go. Proton only works through Bridge on a Mac, and one that needs signing in here has to do that first.", plural(p.skipped, "mailbox").replace("mailboxs", "mailboxes")))))
            .child(row().mt(6.0).child(stop("Cancel")))),
        State::Sent(name) => card.child(words(&format!("{name} has them"), "Choose there which to add.".into())).child(stop("Close")),
        State::Done(name, n) => card.child(words(&format!("{name} is ready"), format!("It added {}.", plural(*n, "mailbox").replace("mailboxs", "mailboxes")))).child(stop("Done")),
        State::Failed(why) => card.child(words("That didn’t work", why.clone())).child(begin("Try Again")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const MOST: usize = 4 << 20;
    const KEY: [u8; 32] = [7; 32];

    /// Runs the Mac's half against what a phone does, and gives how it went.
    fn with(phone: impl FnOnce(u16)) -> Vec<State> {
        let on = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = on.local_addr().unwrap().port();
        let said = Arc::new(Mutex::new(Vec::new()));
        let (to, stop) = (said.clone(), Arc::new(AtomicBool::new(false)));
        let s2 = stop.clone();
        let mac = std::thread::spawn(move || serve(&on, &KEY, b"{\"accounts\":[]}", &s2, Duration::from_secs(8), &|s| to.lock().unwrap().push(s)));
        phone(port);
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        mac.join().unwrap();
        Arc::try_unwrap(said).unwrap().into_inner().unwrap()
    }

    fn call(port: u16, frame: &[u8]) -> (TcpStream, io::Result<Vec<u8>>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        send(&mut s, frame).unwrap();
        let heard = hear(&mut s, MOST);
        (s, heard)
    }

    #[test]
    fn only_a_phone_with_the_key_gets_anything_and_only_once() {
        let hello = |k: &[u8; 32], what: &str| seal(k, what, br#"{"hello":1,"name":"Alex\u0007's iPhone"}"#).unwrap();
        let said = with(|port| {
            // Another key, the wrong kind of frame, a changed byte, and one that says it's endless.
            assert!(call(port, &hello(&[8; 32], HELLO)).1.is_err());
            assert!(call(port, &hello(&KEY, DONE)).1.is_err());
            let mut bad = hello(&KEY, HELLO);
            bad[20] ^= 1;
            assert!(call(port, &bad).1.is_err());
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(&u32::MAX.to_be_bytes()).unwrap();
            assert!(hear(&mut s, MOST).is_err());
            let (mut s, all) = call(port, &hello(&KEY, HELLO));
            let all = all.unwrap();
            assert_eq!(open(&KEY, ALL, &all).unwrap(), b"{\"accounts\":[]}");
            assert!(open(&KEY, HELLO, &all).is_none() && !all.windows(8).any(|w| w == b"accounts"));
            send(&mut s, &seal(&KEY, DONE, br#"{"added":3}"#).unwrap()).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            // The key has been used.
            assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        });
        assert_eq!(said, [State::Sent("Alex's iPhone".into()), State::Done("Alex's iPhone".into(), 3)]);
    }

    /// Sets up the real app on the other end, with made-up accounts. Run by hand: it writes what the code says, read back
    /// from the drawn code when the helper's there, to the file LETTERS_PHONE names.
    #[test]
    #[ignore]
    fn a_real_phone_can_be_set_up() {
        let to = std::env::var("LETTERS_PHONE").unwrap();
        let s = crate::demo::two();
        for a in &s.accounts {
            s.given.borrow_mut().insert(a.email.clone(), "word-word".into());
        }
        let all = s.for_phone().0.to_string();
        let on = TcpListener::bind("0.0.0.0:0").unwrap();
        let words = format!("letters-setup://1/{}", url64(json!({"h": [here().unwrap().to_string()], "p": on.local_addr().unwrap().port(), "k": url64(&KEY)}).to_string().as_bytes()));
        let rows = code(&words).map(|r| r.iter().map(|r| r.iter().map(|b| if *b { '1' } else { '0' }).collect::<String>()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        std::fs::write(format!("{to}.rows"), rows).unwrap();
        std::fs::write(&to, &words).unwrap();
        let said = Mutex::new(Vec::new());
        serve(&on, &KEY, all.as_bytes(), &AtomicBool::new(false), Duration::from_secs(240), &|s| said.lock().unwrap().push(s));
        println!("{:?}", said.lock().unwrap());
        assert!(matches!(said.lock().unwrap().last(), Some(State::Done(_, n)) if *n == s.accounts.len()));
    }

    #[test]
    fn guessing_ends_it() {
        let said = with(|port| for _ in 0..WRONG { call(port, b"guess").1.unwrap_err(); });
        assert!(matches!(&said[..], [State::Failed(_)]));
    }

    #[test]
    fn what_goes_to_a_phone_is_all_it_needs_and_proton_stays() {
        let s = crate::demo::two();
        for a in &s.accounts {
            s.given.borrow_mut().insert(a.email.clone(), "word-word".into());
        }
        let (v, skipped) = s.for_phone();
        assert_eq!((v["accounts"].as_array().unwrap().len(), skipped), (s.accounts.len(), 0));
        let a = &v["accounts"][0];
        assert!(a["secret"]["password"] == "word-word" && a["imap"]["security"] == "tls" && a["smtp"]["host"].as_str().is_some_and(|h| h.contains('.')));
        assert_eq!(url64(b"\xff\xfe\xfd\xfc"), "__79_A");
    }
}
