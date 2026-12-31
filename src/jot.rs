//! A small window for a new message, opened from any app by a shortcut or from the menu bar. The big
//! window can stay closed, or stay on whatever it's showing.

use rune::{Align, Cx, El, Key, KeyEvent, PopupItem, PopupMenu, SharedWindowSpec, Shortcut, Titlebar, Tx, col, el, icon, row, text, text_input};

use crate::app::{App, Page};
use crate::compose::{Draft, Writing};
use crate::pages::{button, field, notes};
use crate::theme::{font, icons, leaded};

const WINDOW: &str = "jot";

/// The shortcuts to choose from, and how they're shown.
pub const KEYS: [(&str, &str); 4] = [("", "Off"), ("ctrl+alt+m", "⌃⌥M"), ("ctrl+alt+n", "⌃⌥N"), ("ctrl+alt+space", "⌃⌥Space")];

/// The message in the small window, and what its window needs to know.
#[derive(Default)]
pub struct Jot {
    pub writing: Option<Writing>,
    /// One that was just sent, while it can still be called back.
    pub gone: Option<(i64, String)>,
    pub open: bool,
    /// Whether it's the window being typed in.
    pub front: bool,
    /// Whether it has yet to be given the caret.
    fresh: bool,
    /// Shows it in the main window, for tests and pictures.
    pub peek: bool,
    key: Option<rune::ShortcutId>,
    /// What went wrong with the shortcut.
    pub trouble: Option<String>,
}

fn jotting(s: &mut App) -> &mut Writing {
    s.jot.writing.as_mut().expect("a message is in the small window")
}

impl App {
    /// Does something to the message in the small window that's written for the big one's.
    fn in_jot<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        std::mem::swap(&mut self.writing, &mut self.jot.writing);
        let (page, quick) = (self.page, self.quick.take());
        let out = f(self);
        std::mem::swap(&mut self.writing, &mut self.jot.writing);
        (self.page, self.quick) = (page, quick);
        out
    }

    /// Listens for the shortcut chosen in Settings, in every app.
    pub fn set_shortcut(&mut self) {
        let Some(handle) = self.handle.clone().filter(|_| !cfg!(test)) else { return };
        if let Some(old) = self.jot.key.take() {
            handle.unregister_shortcut(old).ok();
        }
        self.jot.trouble = None;
        let Ok(keys) = self.prefs.anywhere.parse::<Shortcut>() else { return };
        match handle.register_shortcut(keys, |s: &mut App, tx: &mut Tx| s.open_jot(tx)) {
            Ok(id) => self.jot.key = Some(id),
            Err(_) => self.jot.trouble = Some("Another app has that one. Choose a different one.".into()),
        }
    }

    pub fn open_jot(&mut self, tx: &mut Tx) {
        if self.setting_up() {
            return tx.focus_window("main");
        }
        self.jot.gone = None;
        if self.jot.writing.is_none() {
            let from = self.accounts.iter().find(|a| a.email == self.prefs.from).or(self.accounts.first()).map(|a| a.email.clone()).unwrap_or_default();
            let name = self.my_name(&from);
            self.contacts = self.store.contacts().unwrap_or_default();
            self.jot.writing = Some(Writing::new(Draft { from, remind: self.prefs.remind, ..Draft::default() }, name));
        }
        self.jot.fresh = true;
        if cfg!(test) {
            self.jot.peek = true;
        } else if self.jot.open {
            tx.focus_window(WINDOW);
        } else {
            self.jot.open = true;
            tx.open_shared_window(
                SharedWindowSpec::new(WINDOW, "New Message", (560.0, 420.0), view)
                    .min_size((420.0, 300.0))
                    .titlebar(Titlebar::new(44.0))
                    .centered()
                    .poll(poll)
                    .on_key(key)
                    .on_focus(|s: &mut App, on, _| s.jot.front = on)
                    .on_close(|s: &mut App, tx| s.shut_jot(tx)),
            );
        }
    }

    /// The window went. What was in it is a draft, unless there was nothing.
    fn shut_jot(&mut self, tx: &mut Tx) {
        (self.jot.open, self.jot.front, self.jot.gone) = (false, false, None);
        if self.jot.writing.is_some() {
            self.in_jot(|s| s.stop_writing(tx));
        }
    }

    pub fn send_jot(&mut self, tx: &mut Tx) {
        if self.jot.writing.is_none() {
            return;
        }
        self.in_jot(|s| s.send(tx));
        match &self.jot.writing {
            // Something's missing, and the big window's names for the fields aren't this one's.
            Some(w) => match w.trouble.as_deref() {
                Some(crate::compose::NO_SUBJECT) => tx.focus("jot-subject", false),
                Some(_) => tx.focus("jot-to", false),
                None => {}
            },
            None => self.jot.gone = self.outbox.last().map(|(id, _)| (*id, self.notice.as_ref().map(|n| n.text.clone()).unwrap_or_default())),
        }
    }

    /// Takes back one that hasn't gone yet, into the small window.
    pub fn unsend_jot(&mut self, tx: &mut Tx) {
        let Some((id, _)) = self.jot.gone.take() else { return };
        let Some(i) = self.outbox.iter().position(|(o, _)| *o == id) else { return };
        let Some(d) = self.store.draft(id) else { return };
        self.outbox.remove(i);
        self.notice = None;
        self.store.set_draft(&d, None).ok();
        self.read_drafts();
        let name = self.my_name(&d.from);
        self.jot.writing = Some(Writing::new(d, name));
        tx.focus("jot-body", false);
    }

    /// Moves it to the big window, where there's room for files and the rest.
    pub fn grow_jot(&mut self, tx: &mut Tx) {
        let Some(w) = self.jot.writing.take() else { return };
        self.turn_to(Page::Write, tx);
        self.writing = Some(w);
        self.save_writing();
        self.read_drafts();
        if let Some(h) = &self.handle {
            h.open();
        }
        tx.focus_window("main");
    }

    /// Whether a draft is the one in the small window.
    pub fn in_small_window(&self, id: i64) -> bool {
        id != 0 && self.jot.writing.as_ref().is_some_and(|w| w.draft.id == id)
    }
}

fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if s.jot.writing.is_some() {
        if std::mem::take(&mut s.jot.fresh) {
            tx.focus("jot-to", false);
        }
        s.in_jot(App::save_writing);
        return false;
    }
    // Once it's really gone, so is the window.
    match &s.jot.gone {
        Some((id, _)) if s.outbox.iter().any(|(o, _)| o == id) => tx.wake_at(clock + 0.5),
        _ => tx.close_window(),
    }
    false
}

fn key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.key == Key::Escape {
        tx.close_window();
        return true;
    }
    let _ = s;
    false
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    if app.lock.on {
        return crate::lock::view(app, cx);
    }
    cx.keyboard_focus_only();
    cx.press_on_return();
    let (t, _, hair) = crate::ui::look(app, cx);
    let t = &t;
    let page = col().w_full().h_full().fill(t.bg);
    let Some(w) = &app.jot.writing else {
        let said = app.jot.gone.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();
        return page.child(el().w_full().h(44.0).window_drag()).child(col().w_full().grow(1.0).center().pb(44.0).gap(14.0)
            .child(icon(&icons::LETTER, 30.0).color(t.accent))
            .child(text(said).font(font(14.0, 500.0)).color(t.text))
            .children(app.jot.gone.is_some().then(|| button(t, "jot-undo", "Undo", false).on_press(|s: &mut App, tx: &mut Tx| s.unsend_jot(tx)))));
    };
    let line = |name: &str, inside: El| {
        col().w_full()
            .child(row().w_full().h(36.0).gap(8.0).items_center().child(text(name.to_string()).font(font(13.0, 500.0)).color(t.soft).w(52.0)).child(inside))
            .child(el().w_full().h(hair).fill(t.edge))
    };
    // The buttons that close a window are on the left.
    let bar = row().w_full().h(44.0).pl(80.0).pr(12.0).gap(8.0).items_center().window_drag()
        .child(text("New Message").font(font(13.5, 650.0)).color(t.text).grow(1.0))
        .child(button(t, "jot-grow", "Open in Letters", false).help("For files, formatting and a second look").on_press(|s: &mut App, tx: &mut Tx| s.grow_jot(tx)))
        .child(button(t, "jot-send", if w.notes.is_empty() { "Send" } else { "Send Anyway" }, true).help("Send (⌘Return)").on_press(|s: &mut App, tx: &mut Tx| s.send_jot(tx)));
    let mut body = col().w_full().grow(1.0).min_h(0.0).px(18.0).pb(14.0)
        .child(line("To", field(t, "jot-to", "To", "name@example.com", &w.to, |s| &mut jotting(s).to, "jot-subject")));
    for (name, address) in app.suggest_for(w) {
        let pick = address.clone();
        body = body.child(row().key(format!("jot-suggest-{address}")).role("button").label(format!("Add {address}")).focusable(true).w_full().h(28.0).pl(60.0).gap(8.0).items_center().radius(6.0).hover(t.hover)
            .child(text(name).font(font(13.0, 500.0)).color(t.text))
            .child(text(address).font(font(12.5, 400.0)).color(t.soft).truncate())
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.in_jot(|s| s.take_suggestion(&pick, tx));
                tx.focus("jot-subject", false);
            }));
    }
    let accounts: Vec<String> = app.in_sight().flat_map(|a| std::iter::once(a.email.clone()).chain(app.aliases(&a.email))).collect();
    if accounts.len() > 1 {
        body = body.child(line("From", row().key("jot-from").role("button").label(format!("From {}. Change address", w.draft.sender())).focusable(true).h(24.0).px(8.0).items_center().radius(6.0).fill(t.field)
            .child(text(w.draft.sender().to_string()).font(font(13.0, 400.0)).color(t.text))
            .on_press(move |_: &mut App, tx: &mut Tx| {
                let menu = accounts.iter().fold(PopupMenu::new(), |m, a| m.item(PopupItem::new(a.clone(), a.clone())));
                tx.popup_menu(menu, "jot-from", |s: &mut App, picked, _| {
                    if let Some(a) = picked {
                        s.in_jot(|s| s.write_from(a));
                    }
                });
            })));
    }
    body = body
        .child(line("Subject", field(t, "jot-subject", "Subject", "", &w.subject, |s| &mut jotting(s).subject, "jot-body")))
        .children(w.trouble.as_ref().map(|e| text(e.clone()).key("jot-trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().pt(10.0)))
        .children(notes(t, &w.notes, false).map(|n| n.mt(10.0)))
        .child(text_input(&w.body, leaded(14.0, 400.0, 22.0)).key("jot-body").label("Message").placeholder("Write your message", t.faint)
            .w_full().grow(1.0).min_h(60.0).pt(12.0).color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Start).no_focus_ring()
            .on_edit(|s: &mut App| &mut jotting(s).body)
            .on_submit(|s: &mut App, tx: &mut Tx| s.in_jot(|s| s.new_line(tx))));
    page.child(bar).child(el().w_full().h(hair).fill(t.edge)).child(body)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_shortcut_offered_can_be_used() {
        for (k, _) in super::KEYS.iter().skip(1) {
            assert!(k.parse::<rune::Shortcut>().is_ok(), "{k}");
        }
    }
}
