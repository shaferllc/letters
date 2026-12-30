//! Sending a message. Only `compose` uses this, and only after a person presses a button.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use crate::provider::Kind;
use crate::wire;
use crate::tls;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// It wasn't sent.
    Failed(String),
    /// The connection went as it was being handed over, so it may or may not have been.
    Unsure,
}

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Failed(e.to_string())
}

pub struct Letter {
    /// The account it goes through.
    pub account: String,
    pub from: String,
    pub to: Vec<String>,
    pub raw: Vec<u8>,
}

pub fn send(kind: Kind, user: &str, password: &str, letter: &Letter) -> Result<(), Error> {
    match kind {
        Kind::Google => {
            let host = "smtp.gmail.com";
            let s = tls::secure(tls::dial(host, 465).map_err(failed)?, host).map_err(failed)?;
            let mut s = Session::new(s)?;
            s.submit(user, password, letter)
        }
        Kind::Apple => {
            // Apple starts in the clear and only takes a password once encrypted.
            let host = "smtp.mail.me.com";
            let mut s = Session::new(tls::dial(host, 587).map_err(failed)?)?;
            s.ask("EHLO letters.local", 250)?;
            s.ask("STARTTLS", 220)?;
            let s = tls::secure(s.into_plain()?, host).map_err(failed)?;
            let mut s = Session { s: BufReader::new(s) };
            s.submit(user, password, letter)
        }
        Kind::Other => {
            let to = crate::servers::of(&letter.account).filter(crate::servers::Servers::is_whole).ok_or_else(|| failed("Letters doesn’t know this account’s servers. Sign in to it again."))?;
            let tcp = tls::dial(&to.smtp, to.smtp_port).map_err(failed)?;
            // These begin in the clear, and get a name or password only once they're encrypted.
            let mut s = if [587, 25, 2525].contains(&to.smtp_port) {
                let mut s = Session::new(tcp)?;
                s.ask("EHLO letters.local", 250)?;
                s.ask("STARTTLS", 220)?;
                Session { s: BufReader::new(tls::secure(s.into_plain()?, &to.smtp).map_err(failed)?) }
            } else {
                Session::new(tls::secure(tcp, &to.smtp).map_err(failed)?)?
            };
            s.submit(user, password, letter)
        }
        Kind::Proton => match crate::bridge::smtp_port().map_err(failed)? {
            (port, true) => {
                let s = tls::secure_bridge(tls::dial_bridge(port).map_err(failed)?).map_err(failed)?;
                Session::new(s)?.submit(user, password, letter)
            }
            (port, false) => bridge(port, user, password, letter),
        },
    }
}

/// Hands a message to Proton's Bridge on this Mac.
pub fn bridge(port: u16, user: &str, password: &str, letter: &Letter) -> Result<(), Error> {
    let mut s = Session::new(tls::dial_bridge(port).map_err(failed)?)?;
    s.ask("EHLO letters.local", 250)?;
    s.ask("STARTTLS", 220)?;
    let mut s = Session { s: BufReader::new(tls::secure_bridge(s.into_plain()?).map_err(failed)?) };
    s.submit(user, password, letter)
}

pub struct Session<S: Read + Write> {
    s: BufReader<S>,
}

impl Session<TcpStream> {
    /// The connection, to encrypt. Anything already received came unencrypted, so it's refused.
    fn into_plain(self) -> Result<TcpStream, Error> {
        if self.s.buffer().is_empty() { Ok(self.s.into_inner()) } else { Err(failed("The mail server spoke out of turn.")) }
    }
}

impl<S: Read + Write> Session<S> {
    /// Waits for the greeting.
    pub fn new(stream: S) -> Result<Self, Error> {
        let mut s = Self { s: BufReader::new(stream) };
        s.expect(220)?;
        Ok(s)
    }

    fn reply(&mut self) -> Result<(u16, String), Error> {
        let mut said = String::new();
        for _ in 0..200 {
            let mut line = String::new();
            (&mut self.s).take(4096).read_line(&mut line).map_err(failed)?;
            let Some(code) = line.get(..3).and_then(|c| c.parse().ok()) else {
                return Err(failed("The mail server hung up."));
            };
            said += line.get(4..).unwrap_or_default().trim_end();
            said.push(' ');
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok((code, said.trim().into()));
            }
        }
        Err(failed("The mail server wouldn’t stop talking."))
    }

    fn expect(&mut self, want: u16) -> Result<(), Error> {
        let (code, said) = self.reply()?;
        if code / 10 == want / 10 { Ok(()) } else { Err(failed(format!("{said} ({code})"))) }
    }

    fn put(&mut self, line: &str) -> Result<(), Error> {
        let w = self.s.get_mut();
        w.write_all(format!("{line}\r\n").as_bytes()).and_then(|()| w.flush()).map_err(failed)
    }

    fn ask(&mut self, line: &str, want: u16) -> Result<(), Error> {
        self.put(line)?;
        self.expect(want)
    }

    pub fn submit(&mut self, user: &str, password: &str, letter: &Letter) -> Result<(), Error> {
        for a in letter.to.iter().chain([&letter.from]) {
            if !crate::provider::is_address(a) || !a.is_ascii() || a.contains(['<', '>']) {
                return Err(failed(format!("{a} isn’t an address Letters can send to.")));
            }
        }
        self.ask("EHLO letters.local", 250)?;
        let (how, words) = if crate::google::is_key(password) {
            ("XOAUTH2", crate::google::words(user, password).map_err(|(_, why)| failed(why))?)
        } else {
            ("PLAIN", base64(format!("\0{user}\0{password}").as_bytes()))
        };
        let step = wire::step("Signing in to send", &format!("AUTH {how} ••••••"));
        self.put(&format!("AUTH {how} {words}"))?;
        let known = self.expect(235);
        step.end(known.is_ok(), if known.is_ok() { "Accepted" } else { "Password refused" });
        if known.is_err() {
            crate::google::drop_pass(password);
            return Err(failed("The mail server didn’t accept the password for sending."));
        }
        let step = wire::step("Giving the addresses", &format!("MAIL FROM:<{}> RCPT TO:<{}>", letter.from, letter.to.join("> <")));
        self.ask(&format!("MAIL FROM:<{}>", letter.from), 250)?;
        // All or nothing, so no one is left out without the sender knowing.
        for to in &letter.to {
            self.put(&format!("RCPT TO:<{to}>"))?;
            if let Err(Error::Failed(why)) = self.expect(250) {
                return Err(failed(format!("{to} was refused: {why}")));
            }
        }
        step.end(true, "Accepted");
        let step = wire::step("Handing over the message", &format!("DATA ({} bytes)", letter.raw.len()));
        self.ask("DATA", 354)?;
        let mut body = Vec::with_capacity(letter.raw.len() + 100);
        for line in letter.raw.split(|b| *b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.starts_with(b".") {
                body.push(b'.');
            }
            body.extend_from_slice(line);
            body.extend_from_slice(b"\r\n");
        }
        let w = self.s.get_mut();
        w.write_all(&body).and_then(|()| w.flush()).map_err(failed)?;
        // From here on the server has the whole message.
        let w = self.s.get_mut();
        w.write_all(b".\r\n").and_then(|()| w.flush()).map_err(|_| Error::Unsure)?;
        match self.reply() {
            // What it says here often has the number it's queued under, which helps to trace it.
            Ok((code @ 250..=259, said)) => step.end(true, &format!("{code} {said}")),
            Ok((code, said)) => return Err(failed(format!("{said} ({code})"))),
            Err(_) => return Err(Error::Unsure),
        }
        self.put("QUIT").ok();
        Ok(())
    }
}

pub fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    /// A pretend server that answers in turn, and what it heard.
    fn talk(answers: &'static [&'static str], letter: &Letter) -> (Result<(), Error>, String) {
        let (here, there) = UnixStream::pair().unwrap();
        let server = std::thread::spawn(move || {
            let mut r = BufReader::new(there);
            let (mut heard, mut data) = (String::new(), false);
            r.get_mut().write_all(b"220 hi\r\n").ok();
            let mut answers = answers.iter();
            let mut line = String::new();
            while r.read_line(&mut line).is_ok_and(|n| n > 0) {
                heard += &line;
                if !data || line == ".\r\n" {
                    data = line == "DATA\r\n";
                    let Some(a) = answers.next() else { break };
                    // Letters may have hung up already, which is fine.
                    if r.get_mut().write_all(format!("{a}\r\n").as_bytes()).is_err() {
                        break;
                    }
                }
                line.clear();
            }
            heard
        });
        let done = Session::new(here).and_then(|mut s| s.submit("tom", "pw", letter));
        (done, server.join().unwrap())
    }

    #[test]
    fn a_key_from_google_signs_in_to_send() {
        let key = crate::google::made_up("r-send", "p");
        let (here, mut there) = UnixStream::pair().unwrap();
        there.write_all(b"220 hi\r\n250 ok\r\n334 eyJ9\r\n").unwrap();
        let l = Letter { account: String::new(), from: "a@b.test".into(), to: vec!["x@b.test".into()], raw: Vec::new() };
        let done = Session::new(here).and_then(|mut s| s.submit("a@b.test", &key, &l));
        assert!(matches!(done, Err(Error::Failed(_))));
        let mut heard = String::new();
        there.read_to_string(&mut heard).unwrap();
        assert!(heard.ends_with(&format!("AUTH XOAUTH2 {}\r\n", base64(b"user=a@b.test\x01auth=Bearer p\x01\x01"))), "{heard}");
    }

    #[test]
    fn a_letter_is_handed_over_whole_or_not_at_all() {
        assert_eq!(base64(b"\0a\0bc"), "AGEAYmM=");
        let l = |to: &str| Letter { account: String::new(), from: "tom@a.test".into(), to: vec!["x@b.test".into(), to.into()], raw: b"Subject: Hi\n\n.dot\r\nend".into() };
        const GOOD: &[&str] = &["250-a\r\n250 AUTH", "235 ok", "250 ok", "250 ok", "250 ok", "354 go", "250 queued", "221 bye"];
        let (done, heard) = talk(GOOD, &l("y@b.test"));
        assert_eq!(done, Ok(()));
        assert!(heard.contains("RCPT TO:<x@b.test>\r\nRCPT TO:<y@b.test>\r\nDATA\r\nSubject: Hi\r\n\r\n..dot\r\nend\r\n.\r\n"), "{heard}");
        let (done, heard) = talk(&["250 ok", "235 ok", "250 ok", "250 ok", "550 no such person"], &l("y@b.test"));
        assert!(matches!(done, Err(Error::Failed(w)) if w.contains("y@b.test")) && !heard.contains("DATA"));
        let (done, _) = talk(&["250 ok", "235 ok", "250 ok", "250 ok", "250 ok", "354 go"], &l("y@b.test"));
        assert_eq!(done, Err(Error::Unsure));
        let (done, heard) = talk(GOOD, &l("y@b.test>\r\nDATA"));
        assert!(matches!(done, Err(Error::Failed(_))) && heard.is_empty());
    }
}
