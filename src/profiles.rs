//! Work, home and the like: some accounts together, with a sound and hours of their own. Picking one
//! shows only its mail. Everything else goes on as before, whichever is picked.

use rune::{El, LocalTime, PopupItem, PopupMenu, TextEdit, Tx, col, el, row, text, text_input};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::pages::button;
use crate::theme::{Theme, font};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub accounts: Vec<String>,
    /// One of the Mac's sounds, or none.
    pub sound: String,
    /// The hours it may notify in, and whether only on weekdays. The same hour twice is any time.
    pub from: u32,
    pub to: u32,
    pub weekdays: bool,
    /// Whether it's picked while the Mac's own Focus is on.
    pub focus: bool,
}

impl Profile {
    /// Whether it's a time for its notifications. `day` counts from Sunday.
    pub fn is_on(&self, day: u32, hour: u32) -> bool {
        let hours = match self.from.cmp(&self.to) {
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Less => (self.from..self.to).contains(&hour),
            // Past midnight.
            std::cmp::Ordering::Greater => hour >= self.from || hour < self.to,
        };
        hours && !(self.weekdays && matches!(day, 0 | 6))
    }

    pub fn told(&self) -> String {
        let hour = |h: u32| match h { 0 => "midnight".into(), 12 => "noon".into(), h if h < 12 => format!("{h} AM"), h => format!("{} PM", h - 12) };
        let days = if self.weekdays { " on weekdays" } else { "" };
        if self.from == self.to { if self.weekdays { "Weekdays".into() } else { "Any time".into() } } else { format!("{} to {}{days}", hour(self.from), hour(self.to)) }
    }
}

#[derive(Default)]
pub struct Profiles {
    pub all: Vec<Profile>,
    /// The one picked.
    pub on: Option<usize>,
    /// What was picked before the Mac's Focus picked another.
    pub before: Option<Option<usize>>,
    pub new: TextEdit,
}

const HOURS: [(&str, &str, u32, u32, bool); 6] = [
    ("any", "Any Time", 0, 0, false), ("work", "Weekdays, 9 to 5", 9, 17, true), ("early", "Weekdays, 8 to 6", 8, 18, true), ("days", "Weekdays, All Day", 0, 0, true),
    ("evening", "Evenings, 5 to 10", 17, 22, false), ("day", "Every Day, 8 to 8", 8, 20, false),
];

/// The day of the week, from Sunday, and the hour.
fn moment(now: i64) -> (u32, u32) {
    let t = LocalTime::at(now * 1000);
    let day = (now + i64::from(t.offset)).div_euclid(86_400);
    ((day + 4).rem_euclid(7) as u32, t.hour)
}

impl App {
    pub fn read_profiles(&mut self) {
        self.profiles.all = self.store.setting("profiles").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let on = self.store.setting("profile").unwrap_or_default();
        self.profiles.on = self.profiles.all.iter().position(|p| p.name == on);
    }

    fn keep_profiles(&mut self) {
        self.store.set_setting("profiles", &serde_json::to_string(&self.profiles.all).unwrap_or_default()).ok();
        self.refresh();
    }

    /// The one picked, if it still has an account that's here.
    pub fn profile(&self) -> Option<&Profile> {
        self.profiles.on.and_then(|i| self.profiles.all.get(i)).filter(|p| self.accounts.iter().any(|a| p.accounts.contains(&a.email)))
    }

    /// Whether an account's mail shows, with one account picked or none.
    pub fn shows(&self, only: Option<&str>, account: &str) -> bool {
        if self.is_shut(account) {
            return false;
        }
        match only {
            Some(o) => o == account,
            None => self.profile().is_none_or(|p| p.accounts.iter().any(|a| a == account)),
        }
    }

    pub fn pick_profile(&mut self, i: Option<usize>, tx: &mut Tx) {
        self.profiles.on = i;
        let name = i.and_then(|i| self.profiles.all.get(i)).map(|p| p.name.clone()).unwrap_or_default();
        self.store.set_setting("profile", &name).ok();
        // What was picked may not be part of it.
        if self.only.clone().is_some_and(|o| !self.shows(None, &o)) {
            self.only = None;
        }
        if self.today_of.clone().is_some_and(|o| !self.shows(None, &o)) {
            self.today_of = None;
        }
        self.close_reader();
        self.unpick();
        self.refresh();
        tx.scroll_to_instant(crate::app::LIST, 0.0, 0.0);
    }

    /// Goes to the next, and after the last to everything.
    pub fn next_profile(&mut self, tx: &mut Tx) {
        if self.profiles.all.is_empty() {
            return self.say("Make a profile in Settings, Accounts first");
        }
        let next = self.profiles.on.map_or(0, |i| i + 1);
        self.pick_profile((next < self.profiles.all.len()).then_some(next), tx);
        let said = self.profile().map_or_else(|| "Showing everything".to_string(), |p| format!("Showing {}", p.name));
        self.say(&said);
    }

    /// Whether notifications about an account wait, because every profile it's in is off for now.
    pub fn is_off_hours(&self, account: &str, now: i64) -> bool {
        let (day, hour) = moment(now);
        let mut its = self.profiles.all.iter().filter(|p| p.accounts.iter().any(|a| a == account)).peekable();
        its.peek().is_some() && its.all(|p| !p.is_on(day, hour))
    }

    pub fn profile_sound(&self, account: &str) -> Option<&str> {
        self.profiles.all.iter().find(|p| !p.sound.is_empty() && p.accounts.iter().any(|a| a == account)).map(|p| p.sound.as_str())
    }

    pub fn add_profile(&mut self) {
        let name = self.profiles.new.text.trim().to_string();
        if name.is_empty() {
            return self.say("Type a name for it, such as Work");
        }
        if self.profiles.all.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
            return self.say("There’s one by that name already");
        }
        self.profiles.new = TextEdit::new("");
        self.profiles.all.push(Profile { name, ..Profile::default() });
        self.keep_profiles();
    }

    fn change_profile(&mut self, i: usize, with: impl FnOnce(&mut Profile)) {
        if let Some(p) = self.profiles.all.get_mut(i) {
            with(p);
            self.keep_profiles();
        }
    }

    pub fn drop_profile(&mut self, i: usize, tx: &mut Tx) {
        if i < self.profiles.all.len() {
            let on = self.profiles.on.and_then(|o| self.profiles.all.get(o)).map(|p| p.name.clone());
            self.profiles.all.remove(i);
            let on = self.profiles.all.iter().position(|p| Some(&p.name) == on.as_ref());
            self.keep_profiles();
            self.pick_profile(on, tx);
        }
    }
}

/// The profiles to pick from, on top of the sidebar.
pub fn switch(app: &App, t: &Theme) -> Option<El> {
    if app.profiles.all.is_empty() {
        return None;
    }
    let one = |i: Option<usize>, name: &str| {
        let on = app.profiles.on == i;
        let e = el().key(i.map_or("profile-all".into(), |i| format!("profile-{i}"))).role("tab").checked(on).focus_selected(on).label(name.to_string()).focusable(true).grow(1.0).min_w(0.0).h(26.0).px(6.0).center().radius(6.0)
            .child(text(name.to_string()).font(font(12.5, 600.0)).color(if on { t.text } else { t.soft }).truncate())
            .on_press(move |s: &mut App, tx: &mut Tx| s.pick_profile(i, tx));
        crate::pages::raise(t, e, "profile", on)
    };
    Some(crate::pages::track(t, "tablist", std::iter::once(one(None, "All")).chain(app.profiles.all.iter().enumerate().take(4).map(|(i, p)| one(Some(i), &p.name))).collect()).w_full().mb(8.0))
}

/// The lines of the settings card.
pub fn lines(app: &App, t: &Theme) -> Vec<El> {
    let mut out: Vec<El> = app.profiles.all.iter().enumerate().map(|(i, p)| {
        let who = match p.accounts.iter().filter(|a| app.accounts.iter().any(|x| x.email == **a)).map(String::as_str).collect::<Vec<_>>().as_slice() {
            [] => "No accounts yet".to_string(),
            some => some.join(", "),
        };
        let all: Vec<(String, bool)> = app.in_sight().map(|a| (a.email.clone(), p.accounts.contains(&a.email))).collect();
        let (hours, sound) = (p.clone(), p.sound.clone());
        let at = |what: &str| format!("profile-{what}-{i}");
        let (a, b, c) = (at("accounts"), at("hours"), at("sound"));
        col().w_full().px(16.0).py(11.0).gap(8.0)
            .child(col().w_full().gap(1.0).child(text(p.name.clone()).font(font(13.5, 600.0)).color(t.text)).child(text(who).font(font(12.5, 400.0)).color(t.soft).wrap().w_full()))
            .child(row().w_full().gap(8.0).flex_wrap()
                .child(button(t, &a.clone(), "Accounts…", p.accounts.is_empty()).on_press(move |_: &mut App, tx: &mut Tx| {
                    let menu = all.iter().fold(PopupMenu::new(), |m, (e, on)| m.item(PopupItem::new(e.clone(), e.clone()).checked(*on)));
                    tx.popup_menu(menu, a.as_str(), move |s: &mut App, picked, _| {
                        if let Some(e) = picked.map(str::to_string) {
                            s.change_profile(i, |p| if p.accounts.contains(&e) { p.accounts.retain(|x| *x != e) } else { p.accounts.push(e) });
                        }
                    });
                }))
                .child(button(t, &b.clone(), &format!("Notify: {}", p.told()), false).on_press(move |_: &mut App, tx: &mut Tx| {
                    let menu = HOURS.iter().fold(PopupMenu::new(), |m, (id, name, f, to, w)| m.item(PopupItem::new(*id, *name).checked((hours.from, hours.to, hours.weekdays) == (*f, *to, *w))));
                    tx.popup_menu(menu, b.as_str(), move |s: &mut App, picked, _| {
                        if let Some((_, _, f, to, w)) = HOURS.iter().find(|h| Some(h.0) == picked) {
                            s.change_profile(i, |p| (p.from, p.to, p.weekdays) = (*f, *to, *w));
                        }
                    });
                }))
                .child(button(t, &c.clone(), &if p.sound.is_empty() { "No Sound".to_string() } else { format!("Sound: {}", p.sound) }, false).on_press(move |_: &mut App, tx: &mut Tx| {
                    let menu = crate::folk::SOUNDS.iter().fold(PopupMenu::new().item(PopupItem::new("none", "No Sound").checked(sound.is_empty())).separator(), |m, s| m.item(PopupItem::new(*s, *s).checked(sound == *s)));
                    tx.popup_menu(menu, c.as_str(), move |s: &mut App, picked, _| {
                        if let Some(p) = picked.map(|p| if p == "none" { String::new() } else { p.to_string() }) {
                            crate::folk::play(&p);
                            s.change_profile(i, |x| x.sound = p);
                        }
                    });
                }))
                .child(button(t, &at("focus"), if p.focus { "With Your Mac’s Focus" } else { "Any Focus" }, false).help("Picks this profile while your Mac’s Focus is on. Needs the shortcut in Help, Follow your Mac’s Focus").on_press(move |s: &mut App| {
                    let on = !s.profiles.all.get(i).is_some_and(|p| p.focus);
                    for (j, p) in s.profiles.all.iter_mut().enumerate() { p.focus = on && i == j }
                    s.keep_profiles();
                }))
                .child(button(t, &at("drop"), "Remove", false).on_press(move |s: &mut App, tx: &mut Tx| s.drop_profile(i, tx))))
    }).collect();
    out.push(row().w_full().px(16.0).py(11.0).gap(8.0).items_center()
        .child(row().grow(1.0).h(32.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&app.profiles.new, font(13.5, 400.0)).key("new-profile").label("A new profile’s name").placeholder("New profile, such as Work", t.faint)
            .on_edit(|s: &mut App| &mut s.profiles.new).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, _: &mut Tx| s.add_profile())))
        .child(button(t, "add-profile", "Add", false).on_press(|s: &mut App| s.add_profile())));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_kept_and_can_go_past_midnight() {
        let p = Profile { from: 9, to: 17, weekdays: true, ..Profile::default() };
        assert!(p.is_on(1, 9) && !p.is_on(1, 17) && !p.is_on(0, 12) && !p.is_on(6, 12));
        assert_eq!(p.told(), "9 AM to 5 PM on weekdays");
        let night = Profile { from: 22, to: 6, ..Profile::default() };
        assert!(night.is_on(0, 23) && night.is_on(0, 3) && !night.is_on(0, 12));
        assert!(Profile::default().is_on(0, 0));
        // December 29, 2026 is a Tuesday.
        assert_eq!(moment(1_798_600_000 - 40_000).0, 2);
    }
}
