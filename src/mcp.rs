//! The Model Context Protocol server that Claude and other local agents start.
//!
//! `letters mcp` answers on standard input and output. It passes tool calls to the running app
//! through a socket only this person can open, so the app stays the one place that touches mail
//! and the agent never sees the password.

use std::fs::Permissions;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rune::AppHandle;
use serde_json::{Value, json};

use crate::agent;
use crate::app::{App, folder};

/// Opens the app without bringing it in front.
pub const BEHIND: &str = "--behind";
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const PATIENCE: Duration = Duration::from_secs(30);
const LAUNCH: Duration = Duration::from_secs(15);
const LONGEST: u64 = 1 << 20;

fn socket() -> Option<PathBuf> {
    Some(folder()?.join("agent.sock"))
}

/// Whether the app is running.
pub fn is_open() -> bool {
    socket().is_some_and(|p| UnixStream::connect(p).is_ok())
}

/// Answers agents for as long as the app runs.
pub fn listen(app: AppHandle<App>) {
    std::thread::spawn(move || {
        if let Err(e) = accept(&app) {
            eprintln!("Agents can’t reach Letters: {e}");
        }
    });
}

fn accept(app: &AppHandle<App>) -> io::Result<()> {
    let path = socket().ok_or(io::ErrorKind::NotFound)?;
    if UnixStream::connect(&path).is_ok() {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    // Left behind by a run that ended.
    std::fs::remove_file(&path).ok();
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    for stream in listener.incoming().flatten() {
        answer(app, stream).ok();
    }
    Ok(())
}

/// One call to a connection: a line in and a line out.
fn answer(app: &AppHandle<App>, mut stream: UnixStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(LONGEST)).read_line(&mut line)?;
    // One started by an earlier version doesn't say whose agent it is.
    let (name, args, agent) = match serde_json::from_str::<(String, Value, String)>(&line) {
        Ok(all) => all,
        Err(_) => serde_json::from_str::<(String, Value)>(&line).map(|(n, a)| (n, a, String::new()))?,
    };
    let (send, reply) = mpsc::channel();
    app.update(move |app, tx| {
        send.send(app.agent_asks(&agent, &name, &args, tx)).ok();
    });
    let reply = reply.recv_timeout(PATIENCE).unwrap_or_else(|_| Err("Letters is busy. Try again.".into()));
    writeln!(stream, "{}", json!(reply))
}

pub fn serve() {
    let mut out = io::stdout().lock();
    let who = std::cell::RefCell::new(String::new());
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) => {
                if let Some(n) = named(&request) {
                    *who.borrow_mut() = n;
                }
                respond(&request, &|name, args| forward(name, args, &who.borrow()))
            }
            Err(e) => Some(problem(&Value::Null, -32700, &e.to_string())),
        };
        let Some(reply) = reply else { continue };
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            return;
        }
    }
}

/// What an agent calls itself as it says hello.
fn named(request: &Value) -> Option<String> {
    let c = (request["method"] == "initialize").then(|| &request["params"]["clientInfo"])?;
    Some(c["title"].as_str().or(c["name"].as_str())?.to_string())
}

fn problem(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

type Forward<'a> = &'a dyn Fn(&str, &Value) -> Result<Value, String>;

/// The reply to one message. Notifications get none.
pub fn respond(request: &Value, forward: Forward<'_>) -> Option<Value> {
    let id = request.get("id")?;
    let params = &request["params"];
    let result = match request["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            json!({
                "protocolVersion": VERSIONS.into_iter().find(|v| *v == asked).unwrap_or(VERSIONS[0]),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "letters", "title": "Letters", "version": env!("CARGO_PKG_VERSION")},
                "instructions": agent::instructions(),
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": agent::tools()}),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            if agent::tools().iter().all(|t| t["name"] != name) {
                return Some(problem(id, -32602, &format!("Unknown tool: {name}")));
            }
            let (text, failed) = match forward(name, &params["arguments"]) {
                Ok(v) => (v.to_string(), false),
                Err(e) => (e, true),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": failed})
        }
        other => return Some(problem(id, -32601, &format!("Unknown method: {other}"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// Has the app do something, opening it first if it's closed.
fn forward(name: &str, args: &Value, who: &str) -> Result<Value, String> {
    let path = socket().ok_or("Letters has nowhere to keep mail.")?;
    let ask = || -> io::Result<String> {
        let mut stream = UnixStream::connect(&path).or_else(|_| launch(&path))?;
        stream.set_read_timeout(Some(PATIENCE + Duration::from_secs(5)))?;
        writeln!(stream, "{}", json!([name, args, who]))?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(line)
    };
    let line = ask().map_err(|e| format!("Couldn’t reach Letters: {e}"))?;
    serde_json::from_str::<Result<Value, String>>(&line)
        .unwrap_or_else(|_| Err("Letters closed before it answered.".into()))
}

/// Passes on a link macOS was asked to open.
pub fn link(link: &str) -> bool {
    match forward("open", &json!({"link": link}), "Link") {
        Ok(_) => true,
        Err(e) => {
            eprintln!("{e}");
            false
        }
    }
}

/// Does what someone typed in a terminal, and prints what came of it.
pub fn terminal(args: &[String]) -> bool {
    let piped = || {
        let mut s = String::new();
        if !io::IsTerminal::is_terminal(&io::stdin()) {
            io::stdin().take(LONGEST).read_to_string(&mut s).ok();
        }
        s.trim_end().to_string()
    };
    let (name, ask) = match crate::dev::typed(args, piped) {
        Ok(all) => all,
        Err(why) => {
            for (cmd, about) in crate::dev::COMMANDS.iter().filter(|_| why.is_empty()) {
                println!("{cmd:<30} {about}");
            }
            if !why.is_empty() {
                eprintln!("{why}");
            }
            return why.is_empty();
        }
    };
    match forward(name, &ask, "Terminal") {
        Ok(v) => {
            // What reads it may have heard enough, as head does.
            writeln!(io::stdout(), "{}", if args.iter().any(|a| a == "--json") { v.to_string() } else { crate::dev::printed(name, &v) }).ok();
            true
        }
        Err(e) => {
            eprintln!("{e}");
            false
        }
    }
}

fn launch(socket: &Path) -> io::Result<UnixStream> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let bundle = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"));
    let mut command = if let Some(bundle) = bundle {
        let mut open = Command::new("open");
        open.arg("-g").arg(bundle).args(["--args", BEHIND]);
        open
    } else {
        let mut run = Command::new(&exe);
        run.arg(BEHIND);
        run
    };
    // In a group of its own, so it stays open when the agent ends.
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn()?;
    let began = Instant::now();
    loop {
        match UnixStream::connect(socket) {
            Err(_) if began.elapsed() < LAUNCH => std::thread::sleep(Duration::from_millis(50)),
            done => return done,
        }
    }
}
