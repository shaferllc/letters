//! An AI of someone's own choosing in place of Claude: a model on this Mac or another computer at home, run by
//! Ollama, LM Studio or llama.cpp, or a service that's asked the way OpenAI's is. It gets the same words Claude
//! would and no tools, so all that can come back is text.

use std::io::{self, Read, Write};
use std::time::Duration;

use rune::{PopupItem, PopupMenu, TextEdit, Tx};
use serde_json::{Value, json};

use crate::app::App;
use crate::tls;

/// A model at home may have to be loaded first, and reads slowly.
const PATIENCE: Duration = Duration::from_secs(300);
const QUICK: Duration = Duration::from_secs(6);
const MOST: u64 = 8 << 20;
/// Where Ollama and LM Studio listen when nobody has changed it.
const USUAL: [&str; 2] = ["http://localhost:11434", "http://localhost:1234"];
/// How much room is left for an answer, in tokens.
const ANSWER: usize = 1500;
const SERVICE: &str = "Letters AI";
const WHO: &str = "key";

/// A place to ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ollama,
    /// The way OpenAI does it, which nearly everything else does too.
    Open,
}

/// What came of looking for models.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub busy: bool,
    pub trouble: Option<String>,
    pub models: Vec<String>,
}

/// Reads an address the way people type one. Without http or https in front, it's taken as at home or on the internet by how it looks.
pub fn place(typed: &str) -> Option<Place> {
    let typed = typed.trim().trim_end_matches('/');
    let low = typed.to_lowercase();
    let (secure, rest) = match (low.strip_prefix("https://"), low.strip_prefix("http://")) {
        (Some(r), _) => (Some(true), &typed[typed.len() - r.len()..]),
        (_, Some(r)) => (Some(false), &typed[typed.len() - r.len()..]),
        _ => (None, typed),
    };
    let (at, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match at.strip_prefix('[').and_then(|a| a.split_once(']')) {
        Some((h, p)) => (h, p.strip_prefix(':')),
        None => at.rsplit_once(':').map_or((at, None), |(h, p)| (h, Some(p))),
    };
    let fine = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'));
    if !fine || !path.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let home = host.eq_ignore_ascii_case("localhost") || !host.contains('.') || host.to_lowercase().ends_with(".local") || host.parse::<std::net::IpAddr>().is_ok();
    let secure = secure.unwrap_or(!home);
    let port = match port {
        Some(p) => p.parse().ok()?,
        None if secure => 443,
        None => 11434,
    };
    // The whole address of a question works too.
    let path = path.trim_end_matches("/chat/completions").trim_end_matches("/models").trim_end_matches("/api/chat").trim_end_matches('/');
    Some(Place { secure, host: host.to_lowercase(), port, path: path.into() })
}

impl Place {
    /// Whether it's this Mac.
    pub fn is_here(&self) -> bool {
        self.host == "localhost" || self.host.parse::<std::net::IpAddr>().is_ok_and(|i| i.is_loopback())
    }

    /// Whether it's asked without encryption, which only a computer at home may be.
    pub fn is_home(&self) -> bool {
        !self.secure
    }

    pub fn told(&self) -> String {
        if self.is_here() { "this Mac".into() } else { self.host.clone() }
    }

    fn talk(&self, how: &str, path: &str, key: &str, body: &str, patience: Duration) -> io::Result<(u16, Vec<u8>)> {
        let tcp = if self.secure { tls::dial(&self.host, self.port) } else { tls::dial_home(&self.host, self.port) }?;
        tcp.set_read_timeout(Some(patience))?;
        // What's typed as a key goes in a header, so nothing that could end the line does.
        let key: String = key.chars().filter(char::is_ascii_graphic).collect();
        let key = if key.is_empty() { key } else { format!("Authorization: Bearer {key}\r\n") };
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let asked = format!(
            "{how} {path} HTTP/1.1\r\nHost: {host}:{}\r\nUser-Agent: Letters\r\n{key}Accept: application/json\r\nAccept-Encoding: identity\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port, body.len()
        );
        let mut all = Vec::new();
        let read = if self.secure {
            let mut s = tls::secure(tcp, &self.host)?;
            s.write_all(asked.as_bytes())?;
            s.flush()?;
            s.take(MOST).read_to_end(&mut all)
        } else {
            let mut s = tcp;
            s.write_all(asked.as_bytes())?;
            s.take(MOST).read_to_end(&mut all)
        };
        tls::answer(&all).ok_or_else(|| read.err().unwrap_or_else(|| io::Error::other("It didn’t answer.")))
    }

    fn ask(&self, how: &str, path: &str, key: &str, body: &str, patience: Duration) -> Result<Value, String> {
        let slow = |e: &io::Error| matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut);
        let (code, said) = self.talk(how, path, key, body, patience).map_err(|e| {
            if slow(&e) { format!("Nothing came back from {} in time.", self.told()) } else if self.is_here() { "Nothing on this Mac answers at that address. Open Ollama or LM Studio and start its server.".into() } else { format!("Couldn’t reach {}: {e}", self.host) }
        })?;
        let v: Value = serde_json::from_slice(&said).unwrap_or_default();
        match code {
            200..=299 if v.is_object() => Ok(v),
            200..=299 => Err(format!("What’s at {} isn’t an AI server Letters knows how to ask.", self.told())),
            401 | 403 => Err("It wants a key, or doesn’t take the one it was given.".into()),
            429 => Err("It says that’s too many questions for now, or the account is out of credit.".into()),
            _ => {
                let why = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or_default();
                Err(if why.is_empty() { format!("{} said {code}.", self.told()) } else { format!("{} said: {}", self.told(), why.chars().take(200).collect::<String>()) })
            }
        }
    }

    /// Which way it's asked, where that begins, and the models it has.
    fn meet(&self, key: &str) -> Result<(Kind, String, Vec<String>), String> {
        let names = |v: &Value, list: &str, name: &str| -> Option<Vec<String>> { Some(v[list].as_array()?.iter().filter_map(|m| m[name].as_str()).map(Into::into).collect()) };
        let base = self.path.trim_end_matches("/v1");
        if !self.secure && let Ok(v) = self.ask("GET", &format!("{base}/api/tags"), key, "", QUICK) && let Some(all) = names(&v, "models", "name") {
            return Ok((Kind::Ollama, base.into(), all));
        }
        let paths = if self.path.is_empty() { vec!["/v1".to_string()] } else { vec![self.path.clone(), format!("{}/v1", self.path)] };
        let mut last = String::new();
        for p in paths {
            match self.ask("GET", &format!("{p}/models"), key, "", QUICK) {
                Ok(v) => match names(&v, "data", "id") {
                    Some(all) => return Ok((Kind::Open, p, all)),
                    None => last = format!("What’s at {} isn’t an AI server Letters knows how to ask.", self.told()),
                },
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

/// The models worth offering, as some services list everything they've ever had.
fn sorted(mut all: Vec<String>) -> Vec<String> {
    let other = ["embed", "whisper", "tts", "dall-e", "moderation", "image", "audio", "realtime", "transcribe", "sora", "rerank"];
    all.retain(|m| !other.iter().any(|o| m.to_lowercase().contains(o)));
    all.sort_unstable();
    all.dedup();
    all.truncate(60);
    all
}

/// Finds what's at an address, or at the usual ones on this Mac when there isn't one. Gives the address too.
fn look(typed: &str, key: &str) -> Result<(String, Vec<String>), String> {
    let all: Vec<&str> = if typed.trim().is_empty() { USUAL.to_vec() } else { vec![typed] };
    let mut last = String::new();
    for a in all {
        let Some(p) = place(a) else { return Err("That isn’t an address Letters can use. One looks like http://mini.local:11434.".into()) };
        match p.meet(key) {
            Ok((_, _, m)) if m.is_empty() => last = format!("There’s a server on {}, but it has no models yet.", p.told()),
            Ok((.., m)) => return Ok((a.trim().into(), sorted(m))),
            Err(e) => last = e,
        }
    }
    Err(if typed.trim().is_empty() && !last.contains("no models") { "Nothing found on this Mac. Open Ollama or LM Studio and start its server, or type an address.".into() } else { last })
}

/// Takes what a model thought out loud off its answer.
fn said(text: &str) -> &str {
    text.rsplit_once("</think>").map_or(text, |(_, s)| s).trim()
}

/// Asks, and gives the answer the way Claude Code prints one, so it's read by the same code.
pub fn ask(typed: &str, model: &str, key: &str, words: &str, shape: &Value) -> Result<String, String> {
    let p = place(typed).ok_or("Choose a server and a model in Settings, AI first.")?;
    let (kind, base, _) = p.meet(key)?;
    let full = format!("{words}\n\nAnswer only with JSON that fits this schema: {shape}");
    let turn = json!([{"role": "user", "content": full}]);
    // About three letters to a token, which is on the careful side for English.
    let need = full.chars().count() / 3 + ANSWER;
    let (text, read, wrote) = match kind {
        Kind::Ollama => {
            let about = p.ask("POST", &format!("{base}/api/show"), key, &json!({"model": model}).to_string(), QUICK)?;
            let most = about["model_info"].as_object().into_iter().flatten().find(|(k, _)| k.ends_with(".context_length")).and_then(|(_, v)| v.as_u64()).unwrap_or(8192) as usize;
            if need > most {
                return Err(format!("That’s more than {model} can take in at once. A model with a longer context can."));
            }
            // Ollama quietly drops what doesn't fit unless it's told how much is coming.
            let room = need.next_multiple_of(4096).min(most);
            let v = p.ask("POST", &format!("{base}/api/chat"), key, &json!({"model": model, "messages": turn, "stream": false, "format": shape, "options": {"num_ctx": room, "temperature": 0.2}}).to_string(), PATIENCE)?;
            (v["message"]["content"].as_str().unwrap_or_default().to_string(), v["prompt_eval_count"].clone(), v["eval_count"].clone())
        }
        Kind::Open => {
            let send = |formed: bool| {
                let mut b = json!({"model": model, "messages": turn, "stream": false});
                if formed {
                    b["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "answer", "schema": shape}});
                }
                p.ask("POST", &format!("{base}/chat/completions"), key, &b.to_string(), PATIENCE)
            };
            // Some don't know that way of saying what shape an answer has. It's in the words too.
            let v = send(true).or_else(|e| if e.contains("response_format") || e.contains("schema") { send(false) } else { Err(e) })?;
            (v["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string(), v["usage"]["prompt_tokens"].clone(), v["usage"]["completion_tokens"].clone())
        }
    };
    Ok(json!({"result": said(&text), "usage": {"input_tokens": read, "output_tokens": wrote}}).to_string())
}

/// Who answers, of the three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Claude,
    /// The model that comes with macOS.
    Mac,
    Own,
}

impl App {
    /// Who answers what Letters asks.
    pub fn who(&self) -> Who {
        match self.prefs.thinker.as_str() {
            "mac" => Who::Mac,
            "own" => Who::Own,
            _ => Who::Claude,
        }
    }

    /// Whether there's anyone to ask. Without, what asks isn't shown.
    pub fn can_ask(&self) -> bool {
        match self.who() {
            Who::Claude => self.here.claude,
            Who::Mac => true,
            Who::Own => !self.prefs.own_at.is_empty() && !self.prefs.own_model.is_empty(),
        }
    }

    /// Something said about Claude, said about AI when someone else answers.
    pub fn named(&self, said: &str) -> String {
        if self.who() == Who::Claude { said.into() } else { said.replace("Claude’s", "The AI’s").replace("Claude", "AI") }
    }

    /// How much to send: what Claude can take, a model of one's own, or this Mac's.
    pub fn up_to(&self, claude: usize, own: usize, mac: usize) -> usize {
        match self.who() {
            Who::Claude => claude,
            Who::Own => own,
            Who::Mac => mac,
        }
    }

    /// What it costs, in a few words for under a button.
    pub fn counts_toward(&self) -> &'static str {
        match self.who() {
            Who::Claude => "It counts toward your Claude usage.",
            Who::Mac => "It’s free and stays on this Mac.",
            Who::Own => "It goes to the model you chose.",
        }
    }

    pub fn own_key(&mut self) -> String {
        if self.ai_key.is_none() {
            self.ai_key = Some(self.creds.read_account(SERVICE, WHO).ok().flatten().map(|k| String::from_utf8_lossy(k.secret()).into_owned()).unwrap_or_default());
        }
        self.ai_key.clone().unwrap_or_default()
    }

    fn set_own_key(&mut self, key: &str) {
        let key = key.trim();
        let done = if key.is_empty() { self.creds.delete_account(SERVICE, WHO).map(|_| ()) } else { self.creds.write_account(SERVICE, WHO, key.as_bytes()) };
        if done.is_err() && !key.is_empty() {
            self.say("The Keychain didn’t save the key, so it’s only good until Letters closes");
        }
        self.ai_key = Some(key.into());
        self.prefs.own_key = !key.is_empty();
    }

    /// Takes what's typed in the form and looks for models there.
    pub fn find_models(&mut self, tx: &mut Tx) {
        if self.own.0.busy {
            return;
        }
        let typed = self.own.1.text.trim().to_string();
        let new = self.own.2.text.trim().to_string();
        if !new.is_empty() {
            self.set_own_key(&new);
            self.own.2 = TextEdit::new("").secure();
        }
        // A key is only good for the place it was typed for.
        let moved = place(&typed).map(|p| p.host) != place(&self.prefs.own_at).map(|p| p.host);
        if moved && new.is_empty() && self.prefs.own_key {
            self.set_own_key("");
        }
        let key = if self.prefs.own_key { self.own_key() } else { String::new() };
        self.prefer(|p| {
            p.own_at.clone_from(&typed);
            if moved {
                p.own_model.clear();
            }
        }, tx);
        self.own.0 = Found { busy: true, ..Found::default() };
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let got = look(&typed, &key);
            handle.update(move |app, tx| app.found_models(got, tx));
        });
    }

    pub fn found_models(&mut self, got: Result<(String, Vec<String>), String>, tx: &mut Tx) {
        self.own.0 = Found::default();
        match got {
            Ok((at, models)) => {
                self.own.1 = TextEdit::new(at.clone());
                let now = self.prefs.own_model.clone();
                let pick = if models.contains(&now) { now } else if models.len() == 1 { models[0].clone() } else { String::new() };
                self.prefer(|p| (p.own_at, p.own_model) = (at, pick), tx);
                self.own.0.models = models;
            }
            Err(why) => self.own.0.trouble = Some(why),
        }
    }

    /// Fills in the form with what's in use, when Settings opens.
    pub fn own_form(&mut self) {
        if self.own.1.text.is_empty() {
            self.own.1 = TextEdit::new(self.prefs.own_at.clone());
        }
    }

    pub fn pick_model(&mut self, anchor: &'static str, tx: &mut Tx) {
        let now = self.prefs.own_model.clone();
        let menu = self.own.0.models.iter().fold(PopupMenu::new(), |m, n| m.item(PopupItem::new(n.clone(), n.clone()).checked(*n == now)));
        tx.popup_menu(menu, anchor, |s: &mut App, picked, tx| {
            if let Some(m) = picked {
                s.prefer(|p| p.own_model = m.into(), tx);
            }
        });
    }
}

/// The messages that share the most words with a question, for a model that can't be shown them all. Where it's even, the newest win.
pub fn closest<T>(all: Vec<T>, question: &str, most: usize, words: impl Fn(&T) -> String) -> Vec<T> {
    if all.len() <= most {
        return all;
    }
    let plain = |s: &str| s.to_lowercase();
    let asked: Vec<String> = plain(question).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 && !["the", "and", "when", "what", "who", "how", "did", "does", "was", "for", "from", "with", "that", "this", "have", "has", "are", "about", "any", "much", "where"].contains(w)).map(|w| w.strip_suffix('s').unwrap_or(w).to_string()).collect();
    let mut scored: Vec<(usize, T)> = all.into_iter().map(|m| {
        let has = plain(&words(&m));
        (asked.iter().filter(|w| has.contains(w.as_str())).count(), m)
    }).collect();
    scored.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    scored.into_iter().take(most).map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn addresses_are_read_the_way_people_type_them() {
        let p = |s: &str| place(s).map(|p| (p.secure, p.host, p.port, p.path));
        assert_eq!(p("mini.local:11434"), Some((false, "mini.local".into(), 11434, String::new())));
        assert_eq!(p("localhost"), Some((false, "localhost".into(), 11434, String::new())));
        assert_eq!(p(" http://192.168.1.4:1234/v1/ "), Some((false, "192.168.1.4".into(), 1234, "/v1".into())));
        assert_eq!(p("api.openai.com/v1"), Some((true, "api.openai.com".into(), 443, "/v1".into())));
        assert_eq!(p("https://ai.test/v1/chat/completions"), Some((true, "ai.test".into(), 443, "/v1".into())));
        assert_eq!(p("http://[::1]:8080"), Some((false, "::1".into(), 8080, String::new())));
        for no in ["", "a b", "http://", "x.test\r\nEvil: 1", "x:notaport"] {
            assert_eq!(p(no), None, "{no}");
        }
    }

    /// Answers each connection with what's given for its path, and gives back what was asked.
    fn server(said: &'static [(&'static str, u16, &'static str)]) -> (String, std::sync::mpsc::Receiver<String>) {
        let on = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", on.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut s in on.incoming().flatten() {
                let (mut all, mut b) = (Vec::new(), [0; 4096]);
                loop {
                    let n = s.read(&mut b).unwrap_or(0);
                    all.extend_from_slice(&b[..n]);
                    let text = String::from_utf8_lossy(&all).into_owned();
                    let size = text.split("Content-Length: ").nth(1).and_then(|l| l.split('\r').next()?.parse::<usize>().ok()).unwrap_or(0);
                    if n == 0 || text.split_once("\r\n\r\n").is_some_and(|(_, body)| body.len() >= size) {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&all).into_owned();
                let path = text.split(' ').nth(1).unwrap_or_default().to_string();
                let (code, body) = said.iter().find(|(p, ..)| *p == path).map_or((404, "{}"), |(_, c, b)| (*c, *b));
                write!(s, "HTTP/1.1 {code} X\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n", body.len()).ok();
                tx.send(text).ok();
            }
        });
        (at, rx)
    }

    #[test]
    fn ollama_is_told_how_much_is_coming() {
        let (at, asked) = server(&[
            ("/api/tags", 200, r#"{"models":[{"name":"tiny:1b"},{"name":"nomic-embed-text"}]}"#),
            ("/api/show", 200, r#"{"model_info":{"tiny.context_length":32768}}"#),
            ("/api/chat", 200, r#"{"message":{"content":"<think>hm</think>{\"ids\":[\"4\"]}"},"prompt_eval_count":12,"eval_count":3}"#),
        ]);
        assert_eq!(look(&at, "").unwrap().1, ["tiny:1b"]);
        let got = ask(&at, "tiny:1b", "", &"word ".repeat(6000), &json!({"type": "object"})).unwrap();
        assert_eq!(crate::brief::answer(&got).unwrap(), json!({"ids": ["4"]}));
        let last = asked.try_iter().last().unwrap();
        assert!(last.contains(r#""num_ctx":12288"#) && !last.contains("Authorization"), "{}", &last[last.len() - 200..]);
        // It says so rather than reading half.
        assert!(ask(&at, "tiny:1b", "", &"word ".repeat(30_000), &json!({})).unwrap_err().contains("more than tiny:1b"));
    }

    #[test]
    fn other_servers_are_asked_the_way_openais_is() {
        let (at, asked) = server(&[
            ("/v1/models", 200, r#"{"data":[{"id":"small"}]}"#),
            ("/v1/chat/completions", 200, r#"{"choices":[{"message":{"content":"{\"body\":\"Hi\"}"}}],"usage":{"prompt_tokens":5,"completion_tokens":2}}"#),
        ]);
        let got = ask(&at, "small", "k\r\n1", "Hello", &json!({"type": "object"})).unwrap();
        assert_eq!(crate::brief::answer(&got).unwrap()["body"], "Hi");
        let last = asked.try_iter().last().unwrap();
        assert!(last.contains("Authorization: Bearer k1\r\n") && last.contains("json_schema"));
        // Something that isn't one, like another program on the same port, is told apart.
        let (at, _asked) = server(&[("/v1/models", 200, "[1]")]);
        assert!(look(&at, "").unwrap_err().contains("isn’t an AI server"));
        let (at, _asked) = server(&[("/v1/models", 401, "{}")]);
        assert!(look(&at, "").unwrap_err().contains("wants a key"));
    }

    #[test]
    fn mail_never_goes_out_in_the_open() {
        let e = place("http://1.1.1.1:80").unwrap().talk("GET", "/", "", "", QUICK).unwrap_err();
        assert!(e.to_string().contains("https"), "{e}");
    }

    #[test]
    fn the_messages_nearest_a_question_are_the_ones_shown() {
        let all: Vec<String> = (0..50).map(|i| format!("Offer {i}")).chain(["Vet appointment for Biscuit".into()]).collect();
        let got = closest(all, "When is the vet appointment?", 3, Clone::clone);
        assert_eq!(got, ["Vet appointment for Biscuit", "Offer 0", "Offer 1"]);
    }

    /// Asks a real server: LETTERS_AI is its address, and LETTERS_AI_MODEL the model.
    #[test]
    #[ignore = "needs a model server"]
    fn a_real_model_answers() {
        let at = std::env::var("LETTERS_AI").unwrap();
        let (_, all) = look(&at, "").unwrap();
        let model = std::env::var("LETTERS_AI_MODEL").unwrap_or_else(|_| all[0].clone());
        let clock = std::time::Instant::now();
        let shape = json!({"type": "object", "additionalProperties": false, "required": ["answer", "ids"], "properties": {"answer": {"type": "string"}, "ids": {"type": "array", "maxItems": 5, "items": {"type": "string"}}}});
        let mail = json!([{"id": "7", "from": "Mesa Vet", "text": "Biscuit is booked for January 8 at 3:30 PM."}, {"id": "9", "from": "City Water", "text": "Your bill is $64.12."}]);
        let got = ask(&at, &model, "", &format!("When is the vet appointment? Answer from these messages alone, and give the ids it comes from.\n\n{mail}"), &shape).unwrap();
        let v = crate::brief::answer(&got).unwrap();
        println!("{model} in {:?}: {v}", clock.elapsed());
        assert!(v["answer"].as_str().unwrap().contains('8') && v["ids"].as_array().unwrap().iter().any(|i| i == "7"));
    }

    #[test]
    #[ignore = "needs a model server"]
    fn a_real_model_writes_a_brief_of_made_up_mail() {
        let at = std::env::var("LETTERS_AI").unwrap();
        let (_, all) = look(&at, "").unwrap();
        let mut app = crate::demo::two();
        app.prefs.thinker = "own".into();
        let (words, shape) = app.brief_words(None);
        let clock = std::time::Instant::now();
        let got = ask(&at, &all[0], "", &words, &shape).unwrap();
        let brief: crate::brief::Brief = serde_json::from_value(crate::brief::answer(&got).unwrap()).unwrap();
        println!("{} letters in, {:?}: {brief:?}", words.len(), clock.elapsed());
        app.briefed("", Ok(brief));
        assert!(!app.brief_of(None).unwrap().summary.is_empty());
    }

    /// Asks macOS's own model, through the helper, for each kind of answer Letters wants from it.
    #[test]
    #[ignore = "needs a Mac with Apple Intelligence"]
    fn this_macs_own_model_answers_too() {
        let mut app = crate::demo::two();
        app.prefs.thinker = "mac".into();
        let (words, shape) = app.brief_words(None);
        let rule = json!({"type": "object", "additionalProperties": false, "required": ["can", "why", "address", "says", "unless", "days"], "properties": {
            "can": {"type": "boolean"}, "why": {"type": "string"}, "address": {"type": "string"}, "says": {"type": "string"}, "unless": {"type": "string"}, "days": {"type": "integer", "minimum": 0, "maximum": 365}}});
        for (name, words, shape) in [("brief", words, shape), ("rule", "Someone wants a mail rule: archive mail from news@site.test after 3 days. Fill it in.".into(), rule)] {
            let clock = std::time::Instant::now();
            let said = crate::ai::think(&words, &shape).and_then(|s| crate::brief::answer(&s));
            println!("{name}, {} letters in, {:?}: {said:?}", words.len(), clock.elapsed());
            assert!(said.is_ok());
        }
    }
}
