//! A practice inbox: made-up mail to try anything on before adding an account, or later from Help. It's
//! only in memory, nothing in it is sent, and nothing it does reaches a mail service or this Mac's files.

use rune::{El, Tx, col, row, text};

use crate::app::{App, Page};
use crate::pages::button;
use crate::theme::{Theme, font, leaded};

/// The word that opens it in a Letters of its own.
pub const WORD: &str = "practice";

/// What needs an account, a mail service or this Mac.
const OFF: [&str; 18] = [
    "add-account", "check", "look-for-update", "put-in-update", "update", "news", "be-default", "logos", "photos", "contacts-on", "scripts", "lock", "hidden", "breaches", "everywhere", "dev-mail", "own-window", "jot",
];

/// Where Settings would change this Mac or an account, rather than how the practice inbox looks and works.
pub fn has_pane(pane: crate::settings::Pane) -> bool {
    use crate::settings::Pane;
    !matches!(pane, Pane::General | Pane::Accounts | Pane::Notices | Pane::Privacy | Pane::Claude)
}

pub fn fits(id: &str) -> bool {
    !OFF.contains(&id)
}

/// The app with nothing but made-up mail in it.
pub fn app() -> App {
    let mut s = crate::demo::door();
    crate::demo::gate(&mut s);
    // What needs another app would only half work without real mail.
    s.here = crate::here::Here { manifest: false, claude: false, raycast: false, tools: false, chats: [false; 8] };
    s.practice = true;
    for a in s.accounts.iter().map(|a| a.email.clone()).collect::<Vec<_>>() {
        s.store.set_setting(&format!("name {a}"), "Alex Morgan").ok();
    }
    s.page = Page::Read;
    s.refresh();
    s.start_tour(0);
    s
}

impl App {
    /// Puts the practice inbox where setup was. Setup waits behind it as it was.
    pub fn start_practice(&mut self, tx: &mut Tx) {
        // With accounts, mail may be on its way in, and it must never land here.
        if self.practice || !self.accounts.is_empty() {
            return self.open_practice();
        }
        self.setup.stop();
        let open = self.settings_open;
        let real = std::mem::replace(self, app());
        self.settings_open = open;
        self.real = Some(Box::new(real));
        tx.animated();
    }

    /// Opens it as a second Letters, so the mail here goes on by itself.
    fn open_practice(&mut self) {
        if self.practice || cfg!(test) {
            return;
        }
        match std::env::current_exe().and_then(|me| std::process::Command::new(me).arg(WORD).spawn()) {
            Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
            Err(e) => self.say(&format!("The practice inbox didn’t open: {e}")),
        }
    }

    pub fn leave_practice(&mut self, tx: &mut Tx) {
        let Some(real) = self.real.take() else { return tx.quit() };
        let open = self.settings_open;
        *self = *real;
        self.settings_open = open;
        tx.animated();
        tx.focus("email", false);
    }

    /// What was sent here goes no further than Sent.
    pub fn post_in_practice(&mut self, d: &crate::compose::Draft, raw: Vec<u8>) {
        if let Some(m) = crate::message::read(&raw) {
            let id = 9_000_000 + d.id;
            let e = crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: self.open.filter(|_| !d.answers.is_empty()).unwrap_or(id), link: String::new(), seen: true };
            self.store.add(&d.from, &e, crate::app::now(), &m, false).ok();
        }
        self.posted(d.id, Ok(()), raw);
        self.refresh();
    }
}

/// Says that none of it is real, for as long as it's open.
pub fn sign(app: &App, t: &Theme) -> Option<El> {
    app.practice.then(|| {
        row().w_full().px(10.0).pt(10.0).child(col().key("practice").w_full().px(12.0).py(11.0).gap(9.0).radius(10.0).fill(crate::pages::tint(t))
            .child(col().w_full().gap(1.0)
                .child(text("Practice inbox").font(font(13.0, 650.0)).color(t.text))
                .child(text("The mail is made up, and nothing is sent. Try anything.").font(leaded(12.0, 400.0, 17.0)).color(t.soft).wrap().w_full()))
            .child(button(t, "leave-practice", if app.real.is_some() { "Add My Account" } else { "Close" }, true).on_press(|s: &mut App, tx: &mut Tx| s.leave_practice(tx))))
    })
}

/// What a tutorial says that isn't so here.
pub fn instead(what: &str) -> Option<&'static str> {
    match what {
        "Address it to yourself" => Some("Nothing leaves the practice inbox, so any address will do. The start of a name is enough for people you’ve had mail with. Try Priya."),
        "Send it, if you want to" => Some("It waits a few seconds before it goes. In that time, press Undo in the note at the bottom, or Z, and it opens again. Here it only goes as far as Sent."),
        _ => None,
    }
}
