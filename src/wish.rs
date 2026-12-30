//! Asking for a feature or a change, from the screen it's about. Letters fills in a GitHub issue with what
//! was typed, the screen's name and the versions, and opens it in the browser. The person looks it over
//! and sends it there. Nothing from their mail is in it.

use rune::{Align, El, TextEdit, Tx, col, el, icon, row, text, text_input};

use crate::app::{App, Page, Shelf};
use crate::pages::{button, soft};
use crate::theme::{Theme, font, icons, leaded};

const HOME: &str = "https://github.com/shaferllc/letters/issues";
/// GitHub won't take an address much longer than this lets one be.
const LONGEST: usize = 3000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Change,
    Feature,
    Problem,
}

impl Kind {
    const EACH: [(Self, &'static str, &'static str); 3] = [(Self::Change, "Change", "wish-change"), (Self::Feature, "New Feature", "wish-feature"), (Self::Problem, "Something’s Wrong", "wish-problem")];

    fn name(self) -> &'static str {
        Self::EACH.iter().find(|k| k.0 == self).map_or("", |k| k.1)
    }
}

#[derive(Default)]
pub struct Wish {
    pub screen: String,
    pub kind: Kind,
    pub title: TextEdit,
    pub more: TextEdit,
    /// Whether it's about Settings, which has a window of its own.
    pub in_settings: bool,
}

/// Text as it goes in a web address.
pub fn coded(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn mac() -> String {
    let out = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output();
    out.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|v| !v.is_empty()).map_or_else(|| "macOS".into(), |v| format!("macOS {v}"))
}

impl Wish {
    /// What goes in the issue under what was typed.
    pub fn foot(&self) -> String {
        format!("Screen: {}\nKind: {}\nLetters {}", self.screen, self.kind.name(), crate::updates::VERSION)
    }

    pub fn link(&self, mac: &str) -> String {
        let more: String = self.more.text.trim().chars().take(LONGEST).collect();
        let title: String = self.title.text.trim().chars().take(140).collect();
        format!("{HOME}/new?title={}&body={}", coded(&format!("{}: {title}", self.screen)), coded(&format!("{more}\n\n---\n{}, {mac}", self.foot())))
    }
}

impl App {
    /// What the screen that's up is called.
    pub fn screen_name(&self) -> &'static str {
        match self.page {
            Page::Read if self.shelf != Shelf::Inbox => "A list of mail",
            Page::Read if !self.search.text.trim().is_empty() => "Search",
            Page::Read if self.open.is_some() => "Reading a message",
            Page::Read => "The inbox",
            Page::Write => "Writing a message",
            Page::Drafts => "Drafts",
            Page::Rule => "Making a rule",
            Page::Tasks | Page::ListForm => "Checklists",
            Page::Today => "Today",
            Page::Pass => "Clear the Inbox",
            Page::Files => "Files and Links",
            Page::News => "What’s New",
            Page::Person => "Everything with one person",
            Page::Subs | Page::Purse => "Money and Home",
            Page::Ai => "AI Activity",
            Page::Gate => "Who Gets In",
            Page::Road => "Roadmap",
            Page::Help => "Help",
            Page::Clips => "Clips",
            Page::Issue => "This Week’s Reading",
            Page::Together => "Read Together",
            Page::Week => "Your Week",
            Page::Sweep => "Two-Minute Sweep",
            Page::Room => "Make Room",
            Page::Folk => "People",
            Page::Plans => "Projects",
            Page::Agenda => "Calendar",
            Page::Trips => "Trips",
            Page::Dev => "Developer",
            Page::Places => "Folders",
            Page::Guard => "Privacy",
        }
    }

    pub fn open_wish(&mut self, tx: &mut Tx) {
        self.wish = Some(Wish { screen: self.screen_name().into(), ..Wish::default() });
        tx.focus("wish-title", false);
    }

    pub fn open_wish_in_settings(&mut self, pane: &str, tx: &mut Tx) {
        self.wish = Some(Wish { screen: format!("Settings, {pane}"), in_settings: true, ..Wish::default() });
        tx.focus("wish-title", false);
    }

    pub fn send_wish(&mut self, tx: &mut Tx) {
        let Some(w) = self.wish.as_ref() else { return };
        if w.title.text.trim().is_empty() {
            return self.say("Say what you’d like in a few words first");
        }
        let link = w.link(&mac());
        tx.open_url(&link).ok();
        self.wish = None;
    }
}

pub fn view(app: &App, t: &Theme, in_settings: bool) -> Option<El> {
    let w = app.wish.as_ref().filter(|w| w.in_settings == in_settings)?;
    let field = || el().w_full().px(12.0).radius(8.0).fill(t.field);
    let card = col().key("wish").role("dialog").label("Suggest a change").w(480.0).px(22.0).py(20.0).gap(12.0).radius(16.0).fill(t.bg).border(1.0, t.edge).shadow(12.0, 40.0, t.shadow)
        .child(row().gap(10.0).items_center().child(icon(&icons::ASK, 20.0).color(t.accent)).child(text(format!("Suggest something for {}", w.screen)).font(font(16.5, 700.0)).color(t.text).truncate().min_w(0.0)))
        .child(row().w_full().gap(6.0).flex_wrap().children(Kind::EACH.map(|(k, name, id)| button(t, id, name, w.kind == k).on_press(move |s: &mut App| if let Some(w) = s.wish.as_mut() { w.kind = k }))))
        .child(field().h(38.0).items_center().child(text_input(&w.title, font(14.0, 500.0)).key("wish-title").label("What you’d like, in a few words").placeholder("What you’d like, in a few words", t.faint)
            .on_edit(|s: &mut App| &mut s.wish.get_or_insert_default().title).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().w_full().h_full()
            .on_submit(|s: &mut App, tx: &mut Tx| s.send_wish(tx))))
        .child(field().py(10.0).h(120.0).child(text_input(&w.more, leaded(13.5, 400.0, 20.0)).key("wish-more").label("More about it").placeholder("More about it, if you like. Leave out anything private: everyone can read these.", t.faint)
            .on_edit(|s: &mut App| &mut s.wish.get_or_insert_default().more).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full()))
        .child(soft(t, "It opens on GitHub for you to look over and send, which takes a free GitHub account. It has what you typed, this screen’s name, and which Letters and macOS you have. Nothing from your mail."))
        .child(row().w_full().gap(8.0)
            .child(button(t, "wish-send", "Continue on GitHub", true).on_press(|s: &mut App, tx: &mut Tx| s.send_wish(tx)))
            .child(button(t, "wish-all", "See What Others Asked", false).on_press(|_: &mut App, tx: &mut Tx| { tx.open_url(HOME).ok(); }))
            .child(button(t, "wish-close", "Cancel", false).on_press(|s: &mut App| s.wish = None)));
    Some(el().key("wish-behind").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().fill(rune::Color::srgba(0x0000_0059)).on_press(|s: &mut App| s.wish = None).child(card.on_press(|_: &mut App| {})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_says_where_it_came_from_and_nothing_else() {
        let w = Wish { screen: "Today".into(), title: TextEdit::new("Show the weather & more"), more: TextEdit::new("At the top?\n#1"), ..Wish::default() };
        let l = w.link("macOS 26.1");
        assert!(l.starts_with("https://github.com/shaferllc/letters/issues/new?title=Today%3A%20Show%20the%20weather%20%26%20more&body=At%20the%20top%3F%0A%231%0A%0A---%0AScreen%3A%20Today"), "{l}");
        assert!(l.ends_with("macOS%2026.1"));
        assert_eq!(coded("é/"), "%C3%A9%2F");
    }
}
