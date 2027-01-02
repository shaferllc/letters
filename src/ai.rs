//! Everything AI does with the mail here: what Letters asks Claude, word for word, and what agents
//! do through the MCP server. It's written down on this Mac and shown on a page of its own.

use rune::Tx;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::{App, Page, plural};
use crate::own::Who;

/// How much of each text is kept, and how many entries.
const LONGEST: usize = 40_000;
pub const MOST: i64 = 1000;
/// The texts go after this many days. That it happened stays.
pub const TEXTS: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Use {
    #[serde(skip)]
    pub n: i64,
    /// Seconds since 1970.
    pub at: i64,
    /// The agent's name. Empty when Letters asked.
    pub agent: String,
    pub what: String,
    /// What it was about: a mailbox, a question, a conversation.
    pub about: String,
    pub model: String,
    /// Milliseconds, or 0 while it's still going.
    pub took: i64,
    /// Tokens, by Claude Code's count.
    pub read: i64,
    pub wrote: i64,
    /// Dollars, by Claude Code's own reckoning.
    pub cost: f64,
    pub failed: bool,
    pub sent: String,
    pub got: String,
}

impl Use {
    pub fn is_agent(&self) -> bool {
        !self.agent.is_empty()
    }

    /// Adds what Claude Code says about a question, from the last thing it prints.
    pub fn count(&mut self, said: &str) {
        let v: Value = serde_json::from_str(said.trim()).unwrap_or_default();
        let v = v.as_array().and_then(|a| a.last()).unwrap_or(&v);
        let u = &v["usage"];
        let n = |k: &str| u[k].as_i64().unwrap_or(0);
        self.read = n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens");
        self.wrote = n("output_tokens");
        self.cost = v["total_cost_usd"].as_f64().unwrap_or(0.0);
        if let Some(m) = v["modelUsage"].as_object().and_then(|m| m.iter().max_by_key(|(_, u)| u["outputTokens"].as_i64())) {
            self.model.clone_from(m.0);
        }
    }

    /// Its size, time and cost, in a few words.
    pub fn told(&self) -> String {
        let mut out = Vec::new();
        if self.took > 0 && !self.is_agent() {
            out.push(if self.took < 1000 { "under a second".to_string() } else { plural((self.took / 1000) as usize, "second") });
        }
        if self.read > 0 {
            out.push(format!("{} tokens in, {} out", short(self.read), short(self.wrote)));
        }
        if self.cost > 0.0 {
            out.push(dollars(self.cost));
        }
        out.join(" · ")
    }
}

pub fn dollars(n: f64) -> String {
    if n > 0.0 && n < 0.01 { "under 1¢".into() } else if n < 1.0 { format!("{:.0}¢", n * 100.0) } else { format!("${n:.2}") }
}

fn short(n: i64) -> String {
    if n < 1000 { n.to_string() } else if n < 1_000_000 { format!("{:.1}k", n as f64 / 1000.0).replace(".0k", "k") } else { format!("{:.1}M", n as f64 / 1e6) }
}

/// Asks the model that comes with macOS, through the helper. What it says is put the way Claude Code
/// puts it, so it's read by the same code.
pub fn think(words: &str, shape: &Value) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let helper = crate::web::helper().ok_or("The part of Letters that asks this Mac is missing.")?;
    let mut c = Command::new(helper).arg("think").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let given = json!({"words": words, "shape": shape}).to_string();
    c.stdin.take().ok_or("It didn’t listen.")?.write_all(given.as_bytes()).map_err(|e| e.to_string())?;
    let out = c.wait_with_output().map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => Ok(json!({"result": String::from_utf8_lossy(&out.stdout)}).to_string()),
        Some(8) => Err("That’s too much for this Mac’s own model. Another can be chosen in Settings, AI.".into()),
        Some(7) => Err("This Mac’s own model wouldn’t answer that.".into()),
        _ => Err("This Mac’s own model isn’t there. It needs macOS 26 and Apple Intelligence turned on.".into()),
    }
}

fn cut(s: &str) -> String {
    if s.len() <= LONGEST { s.into() } else { format!("{}\n…", &s[..s.floor_char_boundary(LONGEST)]) }
}

/// What an agent asked for, in words.
fn asked(app: &App, name: &str, args: &Value) -> (String, String) {
    let s = |k: &str| args[k].as_str().map(str::trim).unwrap_or_default().to_string();
    let subject = |v: &Value| v.as_str().and_then(|i| i.parse().ok()).and_then(|i| app.store.get(i).ok().flatten()).map(|m| format!("“{}” from {}", m.subject, m.name));
    let many = || args["ids"].as_array().map_or(0, Vec::len);
    let which = || match args["ids"].as_array().map(Vec::as_slice) {
        Some([one]) => subject(one).unwrap_or_else(|| "1 message".into()),
        _ => plural(many(), "message"),
    };
    match name {
        "list_senders" => ("Looked at who has mail".into(), String::new()),
        "list_messages" => {
            let mut parts = Vec::new();
            for (k, how) in [("query", "with"), ("sender", "from"), ("account", "in")] {
                if !s(k).is_empty() {
                    parts.push(if k == "query" { format!("{how} “{}”", s(k)) } else { format!("{how} {}", s(k)) });
                }
            }
            if args["unread"] == true {
                parts.push("unread".into());
            }
            ("Listed messages".into(), parts.join(", "))
        }
        "read_message" => ("Read a message".into(), subject(&args["id"]).unwrap_or_default()),
        "search_mail" => ("Searched all your mail".into(), format!("“{}”", s("query"))),
        "read_conversation" => ("Read a conversation".into(), subject(&args["id"]).unwrap_or_default()),
        "list_packages" => ("Looked at your packages".into(), String::new()),
        "list_bills" => ("Looked at your bills".into(), String::new()),
        "mark_read" => (if args["read"] == false { "Marked as unread" } else { "Marked as read" }.into(), which()),
        "pin" => (if args["on"] == false { "Unpinned" } else { "Pinned" }.into(), subject(&args["id"]).unwrap_or_default()),
        "archive" => ("Archived".into(), which()),
        "unarchive" => ("Put back in the inbox".into(), which()),
        "draft" => ("Wrote a draft".into(), subject(&args["reply_to"]).map_or_else(|| format!("to {}", s("to")), |r| format!("answering {r}"))),
        "list_checklists" => ("Read your checklists".into(), String::new()),
        "snooze" => ("Snoozed".into(), subject(&args["id"]).unwrap_or_default()),
        other => (other.into(), String::new()),
    }
}

impl App {
    /// Has macOS's own model answer, on this Mac. Written down like the rest, with no cost.
    pub fn have_mac(&mut self, what: &str, about: &str, words: String, shape: Value, then: impl FnOnce(&mut Self, Result<Value, String>) + Send + 'static) {
        let Some(handle) = self.handle.clone() else { return };
        let n = self.began(Use { what: what.into(), about: about.into(), model: "this Mac’s own".into(), sent: words.clone(), ..Use::default() });
        std::thread::spawn(move || {
            let clock = std::time::Instant::now();
            let said = think(&words, &shape);
            let took = clock.elapsed().as_millis() as i64;
            handle.update(move |app, _| {
                let done = app.ended(n, took, said);
                then(app, done);
            });
        });
    }

    /// Asks whoever answers here on a thread of its own, writes that down, and hands on the answer.
    pub fn have_ai(&mut self, what: &str, about: &str, words: String, shape: Value, then: impl FnOnce(&mut Self, Result<Value, String>) + Send + 'static) {
        let who = self.who();
        if who == Who::Mac {
            return self.have_mac(what, about, words, shape, then);
        }
        let Some(handle) = self.handle.clone() else { return };
        let (at, key) = (self.prefs.own_at.clone(), if who == Who::Own && self.prefs.own_key { self.own_key() } else { String::new() });
        let model = if who == Who::Own { self.prefs.own_model.clone() } else { self.prefs.model.clone() };
        let n = self.began(Use { what: what.into(), about: about.into(), model: model.clone(), sent: words.clone(), ..Use::default() });
        std::thread::spawn(move || {
            let clock = std::time::Instant::now();
            let said = if who == Who::Own { crate::own::ask(&at, &model, &key, &words, &shape) } else { crate::brief::run(&words, &shape, &model) };
            let took = clock.elapsed().as_millis() as i64;
            handle.update(move |app, _| {
                let done = app.ended(n, took, said);
                then(app, done);
            });
        });
    }

    /// Writes down that something began, and returns its number.
    pub fn began(&mut self, u: Use) -> i64 {
        let u = Use { at: crate::app::now(), sent: cut(&u.sent), ..u };
        let n = self.store.add_use(&u).unwrap_or_default();
        self.thinking.push(n);
        self.read_uses();
        n
    }

    /// Writes down how it ended.
    pub fn ended(&mut self, n: i64, took: i64, said: Result<String, String>) -> Result<Value, String> {
        self.thinking.retain(|t| *t != n);
        let done = said.as_ref().map_err(Clone::clone).and_then(|s| crate::brief::answer(s));
        if let Some(mut u) = self.store.one_use(n) {
            u.took = took.max(1);
            if let Ok(s) = &said {
                u.count(s);
            }
            u.failed = done.is_err();
            u.got = match &done {
                Ok(v) => cut(&serde_json::to_string_pretty(v).unwrap_or_default()),
                Err(why) => why.clone(),
            };
            self.store.set_use(&u).ok();
        }
        self.read_uses();
        done
    }

    /// Does what an agent asked for, and writes it down.
    pub fn agent_asks(&mut self, agent: &str, name: &str, args: &Value, tx: &mut Tx) -> Result<Value, String> {
        // A link someone opened isn't an agent's doing.
        if name == "open" {
            let done = self.follow_link(args["link"].as_str().unwrap_or_default(), tx);
            if let Err(why) = &done {
                self.say(why);
            }
            return done.map(|()| json!({"opened": true}));
        }
        // The Mac's own Focus, passed on by a shortcut. Agents aren't offered it.
        if name == "focus" {
            let on = args["on"] == true;
            self.focus_with_mac(on, args["profile"].as_str().unwrap_or_default(), tx)?;
            return Ok(json!({"focused": on}));
        }
        // Worded first, since what it does may move the message.
        let (what, about) = asked(self, name, args);
        let done = crate::agent::call(self, name, args, tx);
        let agent: String = agent.chars().filter(|c| !c.is_control()).take(40).collect();
        let got = match &done {
            Ok(v) => match name {
                "list_messages" | "search_mail" => format!("{} of {}", v["messages"].as_array().map_or(0, Vec::len), plural(v["total"].as_u64().unwrap_or(0) as usize, "message")),
                "read_message" => "Given the message’s text".into(),
                "read_conversation" => format!("Given {}", plural(v["messages"].as_array().map_or(0, Vec::len), "message")),
                "archive" => format!("Archived {}", v["archived"]),
                _ => String::new(),
            },
            Err(why) => why.clone(),
        };
        let u = Use {
            at: crate::app::now(), agent: if agent.is_empty() { "An agent".into() } else { agent }, what, about, took: 1, failed: done.is_err(), got,
            sent: if name == "draft" { args["body"].as_str().map(cut).unwrap_or_default() } else { String::new() }, ..Use::default()
        };
        self.store.add_use(&u).ok();
        self.read_uses();
        done
    }

    /// Brings the page up to date, if it's the one on screen.
    pub fn read_uses(&mut self) {
        if self.page == Page::Ai {
            self.uses = self.store.uses().unwrap_or_default();
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn open_ai_now(&mut self) {
        self.page = Page::Ai;
        self.read_uses();
    }

    pub fn open_ai(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Ai, tx);
        self.use_open = None;
        self.store.trim_uses(crate::app::now()).ok();
        self.read_uses();
    }

    pub fn forget_uses(&mut self) {
        self.store.drop_uses(&self.thinking).ok();
        self.use_open = None;
        self.read_uses();
        self.say("AI activity cleared");
    }

    /// Everything about one of them, to copy.
    pub fn use_told(&self, n: i64) -> String {
        self.store.one_use(n).map_or_else(String::new, |u| {
            json!({"what": u.what, "about": u.about, "agent": u.agent, "model": u.model, "sent": u.sent, "got": u.got}).to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_claude_code_counts_is_read() {
        let mut u = Use { model: "sonnet".into(), took: 8_200, ..Use::default() };
        u.count(r#"[{"type":"system"},{"type":"result","total_cost_usd":0.0312,"usage":{"input_tokens":10,"cache_creation_input_tokens":12000,"cache_read_input_tokens":590,"output_tokens":410},"modelUsage":{"claude-haiku":{"outputTokens":5},"claude-sonnet":{"outputTokens":405}}}]"#);
        assert_eq!((u.read, u.wrote, u.model.as_str()), (12_600, 410, "claude-sonnet"));
        assert_eq!(u.told(), "8 seconds · 12.6k tokens in, 410 out · 3¢");
        let mut none = Use::default();
        none.count("not json");
        assert_eq!(none.told(), "");
        assert_eq!((dollars(0.001).as_str(), dollars(2.5).as_str(), short(2000).as_str()), ("under 1¢", "$2.50", "2k"));
    }

    #[test]
    fn long_texts_are_cut_between_letters() {
        assert!(cut(&"é".repeat(LONGEST)).len() <= LONGEST + 5);
    }
}
