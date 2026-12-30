//! Turning mail into items on the project boards in Manifest, through the bridge Manifest comes with.

use std::io::Write;
use std::process::{Command, Stdio};

use rune::Tx;
use serde_json::{Value, json};

use crate::app::App;
use crate::store::Mail;

pub const TOOL: &str = "/Applications/Manifest.app/Contents/MacOS/Manifest";

/// Asks Manifest for something. It opens if it isn't open.
fn tool(name: &str, arguments: &Value) -> Result<Value, String> {
    if !std::path::Path::new(TOOL).exists() {
        return Err("Manifest isn’t installed on this Mac.".into());
    }
    let hello = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "letters", "version": env!("CARGO_PKG_VERSION")}}});
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
    let mut child = Command::new(TOOL).arg("--mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    child.stdin.take().ok_or("Manifest didn’t listen.")?.write_all(format!("{hello}\n{call}\n").as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    answer(&String::from_utf8_lossy(&out.stdout))
}

fn answer(said: &str) -> Result<Value, String> {
    let all = said.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let v = all.into_iter().find(|v| v["id"] == 1).ok_or("Manifest didn’t answer.")?;
    if let Some(e) = v["error"]["message"].as_str() {
        return Err(e.into());
    }
    let text = v["result"]["content"][0]["text"].as_str().unwrap_or_default();
    if v["result"]["isError"] == true { Err(text.chars().take(160).collect()) } else { Ok(serde_json::from_str(text).unwrap_or(Value::Null)) }
}

/// Adds something to do to a board, under To do when it has that, or else under the first heading that isn't for what's done.
fn put(board: &str, name: &str, about: &str) -> Result<Value, String> {
    let mut what = json!({"board": board, "items": [{"name": name, "description": about, "group": "To do"}]});
    tool("add_items", &what).or_else(|e| {
        if !e.contains("group") {
            return Err(e);
        }
        let whole = tool("get_board", &json!({"board": board}))?;
        match open_group(&whole) {
            Some(g) => what["items"][0]["group"] = json!(g),
            None => {
                tool("create_group", &json!({"board": board, "name": "To do"}))?;
            }
        }
        tool("add_items", &what)
    })
}

fn open_group(board: &Value) -> Option<String> {
    board["groups"].as_array()?.iter().filter_map(|g| g["name"].as_str()).find(|n| !["done", "archive", "archived", "shipped"].contains(&n.to_lowercase().as_str())).map(Into::into)
}

/// Words, each once and lowercase, with nothing between them but a space.
fn plain(s: &str) -> String {
    format!(" {} ", s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
}

/// The board something names. The longest name wins, so "Dply Edge" isn't taken for "Dply".
pub fn named<'a>(text: &str, boards: &'a [String]) -> Option<&'a String> {
    let text = plain(text);
    boards.iter().filter(|b| plain(b).trim().len() >= 3 && text.contains(&plain(b))).max_by_key(|b| b.len())
}

/// A subject as the name of something to do.
pub fn item(subject: &str) -> String {
    let mut s = subject.trim();
    loop {
        let was = s;
        for w in ["Re:", "RE:", "Fwd:", "FW:", "Fw:", "Triage:"] {
            s = s.strip_prefix(w).unwrap_or(s).trim_start();
        }
        // A name in brackets says which app, and the board does that.
        if let Some((_, rest)) = s.strip_prefix('[').and_then(|r| r.split_once(']')).filter(|(_, rest)| !rest.trim().is_empty()) {
            s = rest.trim_start();
        }
        if s == was {
            return if s.is_empty() { "Something from mail".into() } else { s.chars().take(200).collect() };
        }
    }
}

impl App {
    /// Gets the names of the boards, and does something once they're here.
    fn with_boards(&mut self, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let got = tool("list_boards", &json!({}));
            handle.update(move |app, tx| match got {
                Ok(v) => {
                    app.keep_boards(&v);
                    then(app, tx);
                }
                Err(e) => app.say(&format!("Couldn’t reach Manifest: {e}")),
            });
        });
    }

    /// Learns the names of the boards the first time, which say which app an alert is about.
    pub fn learn_boards(&mut self) {
        let Some(handle) = self.handle.clone().filter(|_| self.boards.is_empty() && std::path::Path::new(TOOL).exists()) else { return };
        std::thread::spawn(move || {
            // Nobody asked, so nothing is said if it doesn't work.
            let Ok(v) = tool("list_boards", &json!({})) else { return };
            handle.update(move |app, _| {
                app.keep_boards(&v);
                app.look_at_today();
            });
        });
    }

    fn keep_boards(&mut self, v: &Value) {
        self.boards = v.as_array().into_iter().flatten().filter_map(|b| b["name"].as_str().map(Into::into)).collect();
        self.store.set_setting("boards", &json!(self.boards).to_string()).ok();
    }

    fn placed_on(&self) -> serde_json::Map<String, Value> {
        self.store.setting("boards by sender").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// The board a message belongs on: one its subject names, where its sender's went last, or one its sender is named for.
    pub fn board_for(&self, m: &Mail) -> Option<String> {
        let last = || self.placed_on().get(&m.address).and_then(Value::as_str).filter(|b| self.boards.iter().any(|x| x == b)).map(ToString::to_string);
        named(&m.subject, &self.boards).cloned().or_else(last).or_else(|| named(&m.name, &self.boards).cloned())
    }

    /// Puts the newest message of a conversation on its board, or asks which that is.
    pub fn to_board(&mut self, id: i64, at: String) {
        let Some(m) = self.store.get(id).ok().flatten() else { return };
        self.say("Looking at your boards…");
        self.with_boards(move |app, tx| match app.board_for(&m) {
            Some(b) => app.add_to_board(m.id, &b),
            None => {
                app.notice = None;
                let menu = board_menu(app);
                tx.popup_menu(menu, at.as_str(), move |s: &mut App, picked, _| {
                    if let Some(b) = picked.and_then(|p| p.strip_prefix("board ")) {
                        s.add_to_board(m.id, b);
                    }
                });
            }
        });
    }

    /// Puts a message on a board as an item to do.
    pub fn add_to_board(&mut self, id: i64, board: &str) {
        let Some(m) = self.store.get(id).ok().flatten() else { return };
        let mut done = self.on_boards();
        if let Some(b) = done.get(&id.to_string()).and_then(Value::as_str) {
            return self.say(&format!("It’s already on {b}"));
        }
        let mut by = self.placed_on();
        by.insert(m.address.clone(), json!(board));
        self.store.set_setting("boards by sender", &Value::Object(by).to_string()).ok();
        let body = self.store.body(id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
        let said: String = crate::claude::own_words(&body).trim().chars().take(1500).collect();
        let about = format!("From {} <{}>, {}\n\n{said}", m.name, m.address, crate::ui::moment(m.received));
        let name = item(&m.subject);
        let Some(handle) = self.handle.clone() else { return };
        let board = board.to_string();
        std::thread::spawn(move || {
            let got = put(&board, &name, &about);
            handle.update(move |app, _| match got {
                Ok(_) => {
                    done.insert(id.to_string(), json!(board));
                    app.store.set_setting("on boards", &Value::Object(done).to_string()).ok();
                    app.say(&format!("Added to {board} in Manifest"));
                }
                Err(e) => app.say(&format!("Couldn’t add it to {board}: {e}")),
            });
        });
    }

    pub fn on_boards(&self) -> serde_json::Map<String, Value> {
        self.store.setting("on boards").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
}

/// Every board, to pick one.
pub fn board_menu(app: &App) -> rune::PopupMenu {
    app.boards.iter().fold(rune::PopupMenu::new(), |m, b| m.item(rune::PopupItem::new(format!("board {b}"), b.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_is_found_by_the_name_it_goes_by() {
        let all: Vec<String> = ["Dply", "Dply Edge", "Dply Edge (until Dec 9)", "Bilge", "Pilot"].map(Into::into).into();
        let at = |s: &str| named(s, &all).map(String::as_str);
        assert_eq!(at("New error in dply-edge"), Some("Dply Edge"));
        assert_eq!(at("Stripe webhooks are not reaching dply"), Some("Dply"));
        assert_eq!(at("[Bilge] Exception: ServerException"), Some("Bilge"));
        assert_eq!(at("The copilots are up"), None);
    }

    #[test]
    fn a_subject_becomes_something_to_do() {
        assert_eq!(item("Re: [Bilge] Exception: Guzzle"), "Exception: Guzzle");
        assert_eq!(item("Triage: Stripe webhooks are down"), "Stripe webhooks are down");
        assert_eq!(item("[Urgent]"), "[Urgent]");
        assert_eq!(item(""), "Something from mail");
    }

    /// Adds to a real board, named in LETTERS_BOARD. Whoever runs it takes it off again.
    #[test]
    #[ignore = "needs Manifest"]
    fn manifest_takes_an_item() {
        let board = std::env::var("LETTERS_BOARD").unwrap();
        let all = tool("list_boards", &json!({})).unwrap();
        assert!(all.as_array().unwrap().iter().any(|b| b["name"] == board.as_str()));
        assert!(put(&board, "Test from Letters", "Safe to delete").is_ok());
        assert!(put("No such board", "x", "").is_err());
    }

    #[test]
    fn a_new_item_never_starts_out_done() {
        let of = |names: &[&str]| open_group(&json!({"groups": names.iter().map(|n| json!({"name": n})).collect::<Vec<_>>()}));
        assert_eq!(of(&["Done", "Launch gates"]).as_deref(), Some("Launch gates"));
        assert_eq!(of(&["Done"]), None);
    }

    #[test]
    fn what_manifest_says_is_read() {
        let ok = "{\"id\":0,\"result\":{}}\n{\"id\":1,\"result\":{\"content\":[{\"text\":\"[{\\\"name\\\":\\\"Bilge\\\"}]\"}],\"isError\":false}}";
        assert_eq!(answer(ok).unwrap()[0]["name"], "Bilge");
        assert_eq!(answer("{\"id\":1,\"result\":{\"content\":[{\"text\":\"No board\"}],\"isError\":true}}"), Err("No board".into()));
        assert!(answer("").is_err());
    }
}
