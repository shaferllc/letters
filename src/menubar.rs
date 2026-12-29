//! The item in the Mac's menu bar: how much is waiting, the newest of it, and a few things to do.

use rune::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::app::App;
use crate::codes::spaced;
use crate::tabs::Tab;

const WIDE: u32 = 44;
const TALL: u32 = 36;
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
    /// What's unread and counted, by conversation.
    pub fn shown_in_menu_bar(&self) -> Shown {
        if self.lock.on {
            return Shown::default();
        }
        let now = crate::app::now();
        let mut threads: Vec<i64> = Vec::new();
        let mut newest = Vec::new();
        for m in self.mail.iter().filter(|m| !m.seen && !self.is_aside(m, now)) {
            let wanted = match self.prefs.counts.as_str() {
                "people" => matches!(self.tab_of(m), Tab::People | Tab::Invites),
                "all" => true,
                _ => false,
            };
            // With no number, the menu still lists what's new from people.
            let listed = wanted || (self.prefs.counts == "none" && self.tab_of(m) == Tab::People);
            if threads.contains(&m.thread) || !listed {
                continue;
            }
            threads.push(m.thread);
            if newest.len() < LISTED {
                newest.push((m.thread, format!("{}: {}", short(&m.name, 24), short(&m.subject, 44))));
            }
        }
        Shown {
            count: if self.prefs.counts == "none" { 0 } else { threads.len() },
            code: self.code.as_ref().map(|c| (c.id, c.code.clone(), c.who.clone())),
            newest,
            join: self.next_meeting(now),
        }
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
                tray.set_title(shown.title());
                tray.set_menu(shown.menu());
                self.shown = shown;
            }
            return;
        }
        let icon = TrayIcon::rgba(WIDE, TALL, include_bytes!("../assets/menubar.rgba").to_vec()).template(true);
        let spec = TraySpec::new(crate::app::APP_ID, "Letters", icon).tooltip("Letters").menu(shown.menu()).menu_on_primary_click(true);
        let tray = Tray::new(spec, move |e| {
            let TrayEvent::Menu(id) = e else { return };
            let h = handle.clone();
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
            self.tray = Some(tray);
            self.shown = shown;
        }
    }
}
