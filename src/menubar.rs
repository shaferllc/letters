//! The item in the Mac's menu bar: how much is waiting, the newest of it, and a few things to do.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use rune::{Tray, TrayEvent, TrayItem, TraySpec};

use crate::app::App;
use crate::codes::spaced;
use crate::ring::{self, Ring};
use crate::store::Mail;
use crate::tabs::Tab;

/// How many of the newest messages it lists.
const LISTED: usize = 6;

/// What the menu bar shows, kept so it's only changed when something differs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub count: usize,
    pub code: Option<(i64, String, String)>,
    /// The conversations listed, and what each says.
    pub newest: Vec<(i64, String)>,
    /// The meeting that's on or about to be, and the way in.
    pub join: Option<(String, String)>,
}

impl Shown {
    fn menu(&self) -> Vec<TrayItem> {
        let act = |id: &str, label: &str| TrayItem::Action { id: id.into(), label: label.into(), enabled: true };
        let mut out = Vec::new();
        if let Some((says, _)) = &self.join {
            out.extend([act("join", says), TrayItem::Separator]);
        }
        if let Some((id, code, who)) = &self.code {
            out.extend([act(&format!("code {id} {code}"), &format!("Copy {} from {who}", spaced(code))), TrayItem::Separator]);
        }
        if self.newest.is_empty() {
            out.push(TrayItem::Action { id: "none".into(), label: "Nothing unread".into(), enabled: false });
        }
        out.extend(self.newest.iter().map(|(t, says)| act(&format!("open {t}"), says)));
        out.extend([
            TrayItem::Separator,
            act("do jot", "New Message"),
            act("do check", "Check for Mail"),
            TrayItem::Separator,
            act("show", "Open Letters"),
            act("do settings", "Settings…"),
            act("quit", "Quit Letters"),
        ]);
        out
    }

    fn title(&self) -> String {
        if self.count == 0 { String::new() } else { self.count.to_string() }
    }
}

fn short(s: &str, most: usize) -> String {
    if s.chars().count() <= most { s.into() } else { s.chars().take(most - 1).collect::<String>() + "…" }
}

impl App {
    /// The newest unread message of each conversation that counts, and how many are unread in it, newest first.
    pub fn lately(&self, most: usize) -> Vec<(Mail, usize)> {
        let now = crate::app::now();
        let mut out: Vec<(Mail, usize)> = Vec::new();
        let mut at: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        for m in self.mail.iter().filter(|m| !m.seen && !self.is_aside(m, now)) {
            if let Some(i) = at.get(&m.thread) {
                out[*i].1 += 1;
                continue;
            }
            if out.len() == most {
                continue;
            }
            // With no number, what's new from people still counts here.
            let wanted = match self.prefs.counts.as_str() {
                "all" => true,
                "people" => matches!(self.tab_of(m), Tab::People | Tab::Invites),
                _ => self.tab_of(m) == Tab::People,
            };
            if wanted {
                at.insert(m.thread, out.len());
                out.push((m.clone(), 1));
            }
        }
        out
    }

    /// Moves the icon, unless less motion is wanted.
    pub fn ring(&self, ring: Ring) {
        let still = !self.prefs.rings || match self.prefs.motion.as_str() { "none" => true, "all" => false, _ => self.calm.get() };
        if let Some(tray) = self.tray.as_ref().filter(|_| !still) {
            ring::play(tray, ring, self.solid.clone(), &self.ringing);
        }
    }

    /// What's unread and counted, by conversation.
    pub fn shown_in_menu_bar(&self) -> Shown {
        if self.lock.on {
            return Shown::default();
        }
        let all = self.lately(usize::MAX);
        let newest = all.iter().take(LISTED).map(|(m, _)| (m.thread, format!("{}: {}", short(&m.name, 24), short(&m.subject, 44)))).collect();
        Shown {
            count: if self.prefs.counts == "none" { 0 } else { all.len() },
            code: self.code.as_ref().map(|c| (c.id, c.code.clone(), c.who.clone())),
            newest,
            join: self.next_meeting(crate::app::now()),
        }
    }

    /// What the panel counts from, where there's no menu bar: in tests and pictures.
    #[cfg(any(test, debug_assertions))]
    pub fn set_shown(&mut self) {
        self.shown = self.shown_in_menu_bar();
    }

    /// Adds the menu bar item, takes it away, or brings it up to date.
    pub fn set_menu_bar(&mut self) {
        let Some(handle) = self.handle.clone().filter(|_| !cfg!(test)) else { return };
        let shown = self.shown_in_menu_bar();
        let badge = (self.prefs.badge && shown.count > 0).then_some(shown.count as u32);
        rune::taskbar::set_app_badge(badge).ok();
        if !self.prefs.menu_bar {
            self.tray = None;
            return;
        }
        if let Some(tray) = &self.tray {
            if self.shown != shown {
                if let Ok(tray) = tray.lock() {
                    tray.set_title(shown.title());
                    tray.set_menu(shown.menu());
                }
                let solid = !shown.newest.is_empty();
                if self.solid.swap(solid, Ordering::AcqRel) != solid && !self.ringing.load(Ordering::Acquire) {
                    ring::put(tray, ring::still(solid));
                }
                // Something that wasn't there, above what was.
                let came = shown.newest.first().is_some_and(|(t, _)| self.shown.newest.iter().all(|(w, _)| w != t)) && shown.count >= self.shown.count;
                self.shown = shown;
                if came {
                    self.ring(Ring::Came);
                }
            }
            return;
        }
        let solid = !shown.newest.is_empty();
        self.solid.store(solid, Ordering::Release);
        // A press opens the panel, and a right-click the plain menu.
        let spec = TraySpec::new(crate::app::APP_ID, "Letters", ring::still(solid)).tooltip("Letters").menu(shown.menu()).menu_on_primary_click(false);
        let tray = Tray::new(spec, move |e| {
            let h = handle.clone();
            let id = match e {
                TrayEvent::Activate { .. } => return h.update(|app, tx| app.toggle_perch(tx)),
                TrayEvent::Menu(id) => id,
                _ => return,
            };
            match id.split_once(' ') {
                Some(("code", rest)) => {
                    if let Some((id, code)) = rest.split_once(' ').and_then(|(i, c)| Some((i.parse().ok()?, c.to_string()))) {
                        h.update(move |app, tx| app.copy_code(id, &code, tx));
                    }
                }
                Some(("open", thread)) => {
                    if let Ok(t) = thread.parse() {
                        h.update(move |app, tx| {
                            app.choose(None, tx);
                            app.show(t, tx);
                        });
                        h.open();
                    }
                }
                Some(("do", what)) => {
                    let what = what.to_string();
                    h.update(move |app, tx| app.command(&what, tx));
                }
                _ if id == "join" => h.update(|app, tx| {
                    if let Some((_, link)) = app.next_meeting(crate::app::now()) {
                        tx.open_url(&link).ok();
                    }
                }),
                _ if id == "show" => h.open(),
                _ if id == "quit" => h.quit(),
                _ => {}
            }
        });
        if let Ok(tray) = tray {
            tray.set_title(shown.title());
            self.tray = Some(Arc::new(Mutex::new(tray)));
            self.shown = shown;
        }
    }
}
