//! Adding an account: whose mail it is, where to get the password, and signing in.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx};

use crate::app::{App, Status};
use crate::provider::{Kind, domain, is_address, is_icloud};
use crate::sync::{Job, Login};

/// Where Spark's own command line tool is, if someone has it.
const SPARK: [&str; 2] = ["/usr/local/bin/spark", "/opt/homebrew/bin/spark"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Address,
    /// Letters couldn't tell who runs the mail, or it's someone it can't read from.
    Who { elsewhere: bool },
    Password(Kind),
}

pub struct Setup {
    pub step: Step,
    pub email: TextEdit,
    /// The iCloud address to sign in with, when `email` is at a person's own domain.
    pub login: TextEdit,
    /// Whether to ask for `login`, once Apple has refused the address itself.
    pub ask_login: bool,
    pub password: TextEdit,
    pub trouble: Option<String>,
    /// Looking up an address or asking Spark.
    pub busy: bool,
    /// Addresses Spark has. `None` until asked.
    pub found: Option<Vec<String>>,
    pub has_spark: bool,
    pub bridge: crate::bridge::Found,
    /// Whether to sign in to Google in the browser, not with an app password.
    pub browser: bool,
    pub client: Option<crate::google::Client>,
    /// Set to stop waiting for the browser.
    pub asking: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The sign-in under way.
    pub trying: Option<Trying>,
    /// Where the mail of any other service is.
    pub servers: crate::servers::Form,
    /// Whether Microsoft runs the address.
    pub microsoft: bool,
    /// Goes up with each question asked, so a late answer to an old one is ignored.
    asked: u64,
}

pub struct Trying {
    pub run: u64,
    pub jobs: Option<Sender<Job>>,
    pub who: Login,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            step: Step::Address,
            email: TextEdit::new(""),
            login: TextEdit::new(""),
            ask_login: false,
            password: TextEdit::new("").secure(),
            trouble: None,
            busy: false,
            found: None,
            has_spark: !cfg!(test) && SPARK.iter().any(|p| Path::new(p).exists()),
            bridge: crate::bridge::Found::default(),
            browser: false,
            client: None,
            asking: None,
            trying: None,
            servers: crate::servers::Form::default(),
            microsoft: false,
            asked: 0,
        }
    }
}

impl Setup {
    pub fn address(&self) -> String {
        self.email.text.trim().to_lowercase()
    }

    #[cfg(test)]
    pub fn asked(&self) -> u64 {
        self.asked
    }

    /// Begins another question, and gives its number.
    pub fn ask_again(&mut self) -> u64 {
        self.busy = true;
        self.asked += 1;
        self.asked
    }

    pub fn is_waiting(&self, asked: u64) -> bool {
        self.busy && self.asked == asked
    }

    /// Whether to ask for the iCloud address as well.
    pub fn needs_login(&self) -> bool {
        self.ask_login && self.step == Step::Password(Kind::Apple) && !is_icloud(&self.address())
    }

    /// Drops whatever was under way.
    pub fn stop(&mut self) {
        if let Some(stop) = self.asking.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.browser = false;
        self.trying = None;
        self.busy = false;
        self.trouble = None;
        self.ask_login = false;
        self.asked += 1;
        self.password = TextEdit::new("").secure();
    }
}

impl App {
    /// Whether the window shows setup instead of mail.
    pub fn setting_up(&self) -> bool {
        self.adding || self.accounts.is_empty()
    }

    pub fn add_account(&mut self, tx: &mut Tx) {
        self.setup.stop();
        self.setup.step = Step::Address;
        self.setup.email.clear();
        self.setup.login.clear();
        self.adding = true;
        self.look_for_bridge();
        tx.focus("email", false);
    }

    /// Asks for the password of an account already here again.
    pub fn sign_in_again(&mut self, email: &str, tx: &mut Tx) {
        let Some(i) = self.accounts.iter().position(|a| a.email == email) else { return };
        let a = &self.accounts[i];
        let (kind, login) = (a.kind, a.login.clone());
        self.setup.stop();
        self.setup.email = TextEdit::new(email);
        self.setup.ask_login = login != email;
        self.setup.login = TextEdit::new(login);
        self.setup.step = Step::Password(kind);
        self.adding = true;
        self.setup.browser = self.password_of(&self.accounts[i]).is_some_and(|p| crate::google::is_key(&p));
        if kind == Kind::Google {
            self.read_client();
        }
        if kind == Kind::Other {
            self.setup.servers = crate::servers::of(email).map_or_else(Default::default, crate::servers::Form::of);
            if self.setup.login.text != email {
                self.setup.servers.user = TextEdit::new(self.setup.login.text.to_string());
            }
        }
        if self.setup.browser {
            tx.blur();
        } else {
            tx.focus("password", false);
        }
    }

    /// Leaves setup, when there is mail to go to.
    pub fn close_setup(&mut self, tx: &mut Tx) {
        if !self.accounts.is_empty() {
            self.setup.stop();
            self.adding = false;
            tx.blur();
        }
    }

    pub fn setup_back(&mut self, tx: &mut Tx) {
        self.setup.stop();
        self.setup.step = Step::Address;
        tx.focus("email", false);
    }

    /// Goes on from the address to where its password comes from.
    pub fn setup_next(&mut self, tx: &mut Tx) {
        let email = self.setup.address();
        if self.setup.busy {
            return;
        }
        if !is_address(&email) {
            self.setup.trouble = Some("Enter your whole email address.".into());
            return tx.focus("email", false);
        }
        if self.accounts.iter().any(|a| a.email == email && a.status != Status::Denied) {
            self.setup.trouble = Some("That account is already here.".into());
            return;
        }
        self.setup.trouble = None;
        if let Some(kind) = Kind::of_address(&email) {
            return self.setup_pick(kind, tx);
        }
        self.setup.busy = true;
        self.setup.asked += 1;
        let asked = self.setup.asked;
        if let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                let servers = output("/usr/bin/dig", &["+short", "+time=3", "+tries=2", "MX", domain(&email)]);
                handle.update(move |app, tx| app.setup_looked_up(asked, servers.as_deref(), tx));
            });
        }
    }

    /// Takes in the mail servers an address's domain names.
    pub fn setup_looked_up(&mut self, asked: u64, servers: Option<&str>, tx: &mut Tx) {
        if asked != self.setup.asked || !self.setup.busy {
            return;
        }
        self.setup.busy = false;
        let named = servers.unwrap_or_default();
        match Kind::of_servers(named) {
            Some(kind) => self.setup_pick(kind, tx),
            None => {
                // An error from the tool starts with a semicolon and names no server.
                let elsewhere = named.lines().any(|l| l.starts_with(|c: char| c.is_ascii_digit()));
                let microsoft = crate::servers::is_microsoft(domain(&self.setup.address()), named);
                if elsewhere && !microsoft {
                    return self.look_for_servers(named);
                }
                self.setup.step = Step::Who { elsewhere };
                self.setup.microsoft = microsoft;
            }
        }
    }

    pub fn setup_pick(&mut self, kind: Kind, tx: &mut Tx) {
        self.setup.trouble = None;
        if kind == Kind::Proton {
            self.look_for_bridge();
        }
        if kind == Kind::Other {
            let known = crate::servers::known(domain(&self.setup.address()));
            self.setup.servers = known.map_or_else(Default::default, crate::servers::Form::of);
        }
        self.setup.step = Step::Password(kind);
        if kind == Kind::Google {
            self.read_client();
            // With a client made, the browser is the quicker way.
            self.setup.browser = self.setup.client.is_some();
            if self.setup.browser {
                // Nothing to fill in, so it goes straight there.
                tx.blur();
                return self.ask_google(tx);
            }
        }
        tx.focus(if self.setup.needs_login() { "login" } else { "password" }, false);
    }

    /// Asks Spark which addresses it has. Its tool gives those and no passwords.
    pub fn setup_ask_spark(&mut self) {
        if self.setup.busy {
            return;
        }
        self.setup.busy = true;
        self.setup.trouble = None;
        self.setup.asked += 1;
        let asked = self.setup.asked;
        if let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                let tool = SPARK.iter().find(|p| Path::new(p).exists());
                let said = tool.and_then(|t| output(t, &["accounts"]));
                handle.update(move |app, _| app.setup_spark_said(asked, said.as_deref()));
            });
        }
    }

    pub fn setup_spark_said(&mut self, asked: u64, said: Option<&str>) {
        if asked != self.setup.asked || !self.setup.busy {
            return;
        }
        self.setup.busy = false;
        let found = said.map(addresses).unwrap_or_default();
        if found.is_empty() {
            self.setup.trouble = Some("Spark didn’t answer. Open Spark, then try again.".into());
        } else {
            self.setup.found = Some(found);
        }
    }

    /// Goes on with an address that's been used with Bridge.
    pub fn setup_use_bridge(&mut self, email: &str, tx: &mut Tx) {
        self.setup.email = TextEdit::new(email);
        self.setup_pick(Kind::Proton, tx);
    }

    pub fn setup_use(&mut self, email: &str, tx: &mut Tx) {
        self.setup.email = TextEdit::new(email);
        self.setup_next(tx);
    }

    pub fn setup_open(&mut self, url: &str, tx: &mut Tx) {
        if tx.open_url(url).is_err() {
            self.setup.trouble = Some(format!("Your browser didn’t open. Go to {url}"));
        }
    }

    pub fn sign_in(&mut self, tx: &mut Tx) {
        let Step::Password(kind) = self.setup.step else { return };
        if self.setup.trying.is_some() {
            return;
        }
        let email = self.setup.address();
        let typed = self.setup.login.text.trim().to_lowercase();
        let login = if self.setup.needs_login() && !typed.is_empty() { typed } else { email.clone() };
        if kind == Kind::Other {
            let servers = match self.setup.servers.typed(&email) {
                Ok(s) => s,
                Err(why) => {
                    self.setup.servers.open = true;
                    self.setup.trouble = Some(why);
                    return;
                }
            };
            // A password someone chose can have spaces in it.
            let password = self.setup.password.text.to_string();
            if password.is_empty() {
                self.setup.trouble = Some("Type the password here.".into());
                return tx.focus("password", false);
            }
            let user = self.setup.servers.user.text.trim().to_string();
            self.setup.trouble = None;
            crate::servers::keep(&email, servers);
            return self.try_signing_in(Login { login: if user.is_empty() { email.clone() } else { user }, email, kind, password });
        }
        // Google shows app passwords in four groups with spaces between.
        let password: String = self.setup.password.text.split_whitespace().collect();
        if !is_address(&login) {
            self.setup.trouble = Some("Enter the whole address, ending in @icloud.com.".into());
            tx.focus("login", false);
        } else if password.is_empty() {
            self.setup.trouble = Some("Paste the password here.".into());
            tx.focus("password", false);
        } else {
            self.setup.trouble = None;
            if kind == Kind::Proton {
                crate::tls::forget_bridge();
            }
            self.try_signing_in(Login { email, kind, login, password });
        }
    }

    pub fn try_signing_in(&mut self, who: Login) {
        let (run, jobs) = self.connect(&who);
        self.setup.trying = Some(Trying { run, jobs, who });
    }

    /// The sign-in failed, so the form stays up and says why.
    pub fn setup_failed(&mut self, why: String) {
        self.setup.trying = None;
        self.setup.trouble = Some(why);
    }

    /// The service refused the name or the password, and doesn't say which.
    pub fn setup_denied(&mut self, tx: &mut Tx) {
        let Some(t) = self.setup.trying.take() else { return };
        let login = t.who.login;
        self.setup.trouble = Some(match t.who.kind {
            Kind::Google if crate::google::is_key(&t.who.password) => format!(
                "Google’s sign-in worked, but Gmail wouldn’t open {login}. Try again and choose that same account in the browser. If you did, its company may not allow mail apps, which its Google administrator can change."
            ),
            Kind::Google => "Gmail didn’t accept that. Check the address, and that this is an app password, not your usual one.".into(),
            Kind::Proton if t.who.password.len() != 22 => format!(
                "Bridge didn’t accept that. Its own passwords are usually 22 characters, and this one is {}. Copy the one under Mailbox Details in Bridge, not your Proton password.",
                t.who.password.chars().count()
            ),
            Kind::Proton => format!("Bridge didn’t accept that for {login}. Check that the address is on the account signed in to Bridge, and copy the password again."),
            Kind::Other => {
                let app = !self.setup.servers.found.password.is_empty();
                self.setup.servers.open |= !app;
                format!("{} didn’t accept that. Check the password{}.", self.setup.servers.found.name, if app { ". It has to be one made for apps, not your usual one" } else { ", and the user name and servers below" })
            }
            Kind::Apple if is_icloud(&login) => {
                format!("iCloud didn’t accept that. Check {login}, and that this is an app-specific password.")
            }
            Kind::Apple => {
                self.setup.ask_login = true;
                tx.focus("login", false);
                format!("Apple didn’t accept {login} with that password. Add the @icloud.com address on the same account above, and try again.")
            }
        });
    }

    /// The sign-in worked. Goes on to the next address Spark had, or to the mail.
    pub fn setup_done(&mut self, tx: &mut Tx) {
        self.setup.stop();
        self.setup.step = Step::Address;
        self.setup.email.clear();
        self.setup.login.clear();
        let more = self.setup.found.iter().flatten().any(|f| self.accounts.iter().all(|a| a.email != *f));
        self.adding = more;
        if !more {
            tx.blur();
        }
    }
}

/// What a tool prints, given a few seconds to do it.
pub fn output(tool: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut all = String::new();
        std::io::Read::read_to_string(&mut out, &mut all).ok().map(|_| all)
    });
    let until = Instant::now() + Duration::from_secs(12);
    while !reader.is_finished() {
        if Instant::now() > until {
            child.kill().ok();
            child.wait().ok();
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    child.wait().ok();
    reader.join().ok()?
}

/// The accounts in what `spark accounts` prints, as in `Email Account: tj@example.test (Access: …)`.
fn addresses(said: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in said.lines() {
        let Some(rest) = line.trim().strip_prefix("Email Account: ") else { continue };
        let email = rest.split_whitespace().next().unwrap_or_default().to_lowercase();
        if is_address(&email) && !out.contains(&email) {
            out.push(email);
        }
    }
    out
}
