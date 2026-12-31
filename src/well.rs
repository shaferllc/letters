//! Whether Letters is all right: each account, what's still to be sent, and the mail and copies kept here.
//! It's at the top of Server Activity, which the words at the bottom left open.

use std::cell::Cell;

use rune::{El, Tx, col, el, row, text};

use crate::app::{App, Status, now, plural};
use crate::pages::button;
use crate::settings::Pane;
use crate::theme::{Theme, font, leaded};

/// How long an account can go without being checked before that's worth saying.
const LONG: i64 = 1800;
const DAY: i64 = 86_400;

/// What a line's button does.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    None,
    SignIn(String),
    Check,
    Outbox,
    Privacy,
}

/// One thing about how it's going, and whether it needs a look.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub bad: bool,
    pub name: String,
    pub about: String,
    pub fix: Fix,
}

/// How much mail is here, counted at most once a minute: when, how many messages and how many bytes.
pub type Much = Cell<Option<(i64, usize, u64)>>;

fn ago(secs: i64) -> String {
    match secs {
        ..60 => "just now".into(),
        60..3600 => format!("{} ago", plural((secs / 60) as usize, "minute")),
        3600..DAY => format!("{} ago", plural((secs / 3600) as usize, "hour")),
        _ => format!("{} ago", plural((secs / DAY) as usize, "day")),
    }
}

impl App {
    fn much(&self, now: i64) -> (usize, u64) {
        if let Some((_, n, b)) = self.kept.much.get().filter(|(at, ..)| now - at < 60) {
            return (n, b);
        }
        let n = self.store.how_many().unwrap_or(0);
        let b = self.store.size().max(0) as u64;
        self.kept.much.set(Some((now, n, b)));
        (n, b)
    }

    /// Everything worth knowing, with accounts first.
    pub fn how_it_goes(&self, now: i64) -> Vec<Fact> {
        let mut out: Vec<Fact> = self.in_sight().map(|a| {
            let left = self.unsent(&a.email);
            let (mut bad, mut about, mut fix) = match &a.status {
                Status::Denied => (true, "Needs signing in again. Nothing new comes until then".to_string(), Fix::SignIn(a.email.clone())),
                Status::Offline(why) => (true, format!("{why} Letters keeps trying"), Fix::Check),
                Status::Checking => (false, "Checking now".into(), Fix::None),
                Status::Checked(at) if now - at > LONG => (true, format!("Last checked {}", ago(now - at)), Fix::Check),
                Status::Checked(at) => (false, format!("Checked {}", ago(now - at)), Fix::None),
            };
            if left > 0 {
                about += &format!(". {} of yours to send", plural(left, "change"));
                if !bad && left > 200 {
                    (bad, fix) = (true, Fix::Check);
                }
            }
            Fact { bad, name: a.email.clone(), about, fix }
        }).collect();
        // One that was due a while ago is stuck.
        let late = self.outbox.iter().filter(|(_, at)| now - at > 300).count();
        if late > 0 {
            out.push(Fact { bad: true, name: format!("{} should have gone by now", plural(late, "message")), about: "Open Drafts to see it, and send it again".into(), fix: Fix::Outbox });
        }
        let (n, bytes) = self.much(now);
        let room = if bytes > 0 { format!(", {} MB", (bytes >> 20).max(1)) } else { String::new() };
        let sealed = if self.kept.on { ", encrypted" } else { ". Not encrypted by Letters" };
        out.push(Fact { bad: false, name: "Mail on this Mac".into(), about: format!("{}{room}{sealed}", plural(n, "message")), fix: if self.kept.on { Fix::None } else { Fix::Privacy } });
        if let Some(newest) = self.backups().first().and_then(|p| Some((p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64, crate::backup::day(p)))) {
            let old = now - newest.0 > 3 * DAY;
            out.push(Fact { bad: old, name: "Copy of your settings and rules".into(), about: format!("Last made {}", newest.1), fix: if old { Fix::Privacy } else { Fix::None } });
        }
        out
    }

    fn fix_it(&mut self, f: &Fix, tx: &mut Tx) {
        match f {
            Fix::None => {}
            Fix::SignIn(a) => self.sign_in_again(a, tx),
            Fix::Check => self.check(),
            Fix::Outbox => self.command("drafts", tx),
            Fix::Privacy => self.pane = Pane::Privacy,
        }
    }
}

pub fn view(app: &App, t: &Theme, card: impl FnOnce(Vec<El>) -> El) -> El {
    let facts = app.how_it_goes(now());
    let bad = facts.iter().filter(|f| f.bad).count();
    let head = match bad {
        0 => "Everything’s working".to_string(),
        1 => "One thing needs a look".into(),
        n => format!("{n} things need a look"),
    };
    let lines = facts.into_iter().enumerate().map(|(i, f)| {
        let color = if f.bad { t.danger } else { t.accent };
        let name = match f.fix {
            Fix::None => "",
            Fix::SignIn(_) => "Sign In",
            Fix::Check => "Try Now",
            Fix::Outbox => "Open Drafts",
            Fix::Privacy => "Privacy",
        };
        let fix = f.fix.clone();
        row().key(format!("fact-{i}")).w_full().px(16.0).py(11.0).gap(12.0).items_center()
            .child(el().size(8.0, 8.0).radius(4.0).fill(color))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(f.name).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(f.about).font(leaded(12.5, 400.0, 18.0)).color(if f.bad { t.danger } else { t.soft }).wrap().w_full()))
            .children((!name.is_empty()).then(|| button(t, &format!("fix-{i}"), name, f.bad).on_press(move |s: &mut App, tx: &mut Tx| s.fix_it(&fix, tx))))
    }).collect();
    col().w_full().gap(8.0)
        .child(text(head).key("well").role("heading").font(font(17.0, 700.0)).color(if bad > 0 { t.danger } else { t.text }).pl(2.0))
        .child(card(lines))
}
