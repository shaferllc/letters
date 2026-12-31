//! Locking the window. Touch ID, a watch or the Mac's password opens it, and macOS does the asking.

use std::process::{Command, Stdio};

use rune::{Cx, El, Tx, col, el, icon, text};

use crate::app::{App, now};
use crate::theme::{font, icons};

/// When it locks: never, when Letters opens, or once it's been in the background this many minutes.
pub const WHEN: [(&str, &str); 5] = [("", "Never"), ("0", "Right away"), ("5", "After 5 minutes"), ("30", "30 minutes"), ("open", "Only at launch")];

#[derive(Default)]
pub struct Lock {
    pub on: bool,
    pub asking: bool,
    /// When Letters went to the background.
    away: Option<i64>,
}

/// Has macOS ask. True once it's satisfied.
pub fn ask() -> bool {
    let Some(helper) = crate::web::helper() else { return false };
    Command::new(helper).arg("unlock").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

impl App {
    /// Locks as Letters starts, if someone wants that.
    pub fn lock_at_start(&mut self) {
        if !self.prefs.lock.is_empty() || self.kept.stuck.is_some() {
            self.lock.on = true;
        }
    }

    /// Locks now. The menu bar stops showing who wrote, too.
    pub fn lock_now(&mut self) {
        self.shut.open = false;
        self.tell_shut();
        self.refresh();
        self.save_writing();
        self.lock.on = true;
        self.set_menu_bar();
    }

    /// Follows Letters going to the background and coming back.
    pub fn watch_focus(&mut self, front: bool) {
        self.watch_focus_at(front, now());
    }

    pub fn watch_focus_at(&mut self, front: bool, at: i64) {
        if !front {
            self.lock.away.get_or_insert(at);
            return;
        }
        let away = self.lock.away.take();
        // Asking puts another window in front, which isn't going away.
        if self.lock.on || self.lock.asking {
            return;
        }
        if let (Some(since), Ok(minutes)) = (away, self.prefs.lock.parse::<i64>())
            && at - since >= (minutes * 60).max(20)
        {
            self.lock_now();
            self.unlock();
        }
    }

    pub fn unlock(&mut self) {
        if !self.lock.on || self.lock.asking || self.kept.stuck.is_some() {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        self.lock.asking = true;
        std::thread::spawn(move || {
            let yes = ask();
            handle.update(move |app, _| app.asked_to_unlock(yes));
        });
    }

    pub fn asked_to_unlock(&mut self, yes: bool) {
        self.lock.asking = false;
        self.lock.away = None;
        if yes && self.lock.on {
            self.lock.on = false;
            self.set_menu_bar();
        }
    }

    /// Changes when it locks. Turning it on or off takes the same as opening it, so nobody else can.
    pub fn choose_lock(&mut self, when: String) {
        if when == self.prefs.lock || self.lock.asking {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        self.lock.asking = true;
        std::thread::spawn(move || {
            let yes = ask();
            handle.update(move |app, tx| {
                app.asked_to_unlock(yes);
                if yes {
                    app.prefer(|p| p.lock = when, tx);
                } else {
                    app.say("That wasn’t confirmed, so nothing changed");
                }
            });
        });
    }
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    cx.keyboard_focus_only();
    cx.press_on_return();
    let (t, _, _) = crate::ui::look(app, cx);
    if let Some(why) = &app.kept.stuck {
        return col().w_full().h_full().fill(t.bg).child(el().w_full().h(crate::ui::BAR_H).window_drag()).child(col().w_full().grow(1.0).center().pb(crate::ui::BAR_H).child(crate::seal::stuck(&t, why)));
    }
    col().w_full().h_full().fill(t.bg).child(el().w_full().h(crate::ui::BAR_H).window_drag()).child(
        col().w_full().grow(1.0).center().pb(crate::ui::BAR_H).gap(14.0)
            .child(el().size(72.0, 72.0).center().radius(36.0).fill(t.accent.alpha(if t.dark { 0.18 } else { 0.1 })).child(icon(&icons::KEY, 32.0).color(t.accent)))
            .child(text("Letters is locked").font(font(19.0, 700.0)).color(t.text))
            .child(crate::pages::button(&t, "unlock", if app.lock.asking { "Waiting…" } else { "Unlock" }, true).on_press(|s: &mut App, _: &mut Tx| s.unlock())),
    )
}
