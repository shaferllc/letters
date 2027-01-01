//! Asking for a feature or a change, from the screen it's about. Letters fills in a GitHub issue with what
//! was typed, the screen's name and the versions, and opens it in the browser. The person looks it over
//! and sends it there. Nothing from their mail is in it. A picture of the screen can go with it, with
//! everything but Letters' own words covered (`shy.rs`). A link can't carry one, so it's copied to paste.

use rune::{Align, ClipboardOffer, Color, Drag, El, Phase, Pixels, TextEdit, Tx, col, el, icon, row, text, text_input};

use crate::app::{App, Page, Shelf};
use crate::ink::Picture;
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
    /// Whether it's a report offered because Letters closed by itself.
    pub crashed: bool,
    pub shot: Option<Shot>,
    /// While the picture is taken, and the card is out of the way.
    pub away: bool,
}

type Spot = (f32, f32);

/// The picture that goes with a request. Only the covered one is ever kept.
pub struct Shot {
    clean: Picture,
    pub now: Picture,
    pixels: Pixels,
    /// Whether dragging covers more, rather than marking the part that's meant.
    covering: bool,
    /// What's being dragged, in the picture's own points.
    drag: Option<(Spot, Spot)>,
}

const RED: u32 = 0xEF4444;
const PASTE: &str = "**Click here and press ⌘V to paste your picture, then delete this line.**";

impl Shot {
    pub fn new(p: Picture) -> Self {
        Self { pixels: p.pixels(), clean: p.clone(), now: p, covering: false, drag: None }
    }

    pub fn mark(&mut self, a: Spot, b: Spot) {
        // A press that didn't go anywhere isn't a mark.
        if (a.0 - b.0).abs().max((a.1 - b.1).abs()) < 6.0 {
            return;
        }
        if self.covering {
            self.now.cover(a, b, [0x80, 0x80, 0x80]);
        } else {
            self.now.frame(a, b, [(RED >> 16) as u8, (RED >> 8) as u8, RED as u8]);
        }
        self.pixels = self.now.pixels();
    }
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
        let picture = if self.shot.is_some() { format!("\n\n{PASTE}") } else { String::new() };
        format!("{HOME}/new?title={}&body={}", coded(&format!("{}: {title}", self.screen)), coded(&format!("{more}{picture}\n\n---\n{}, {mac}", self.foot())))
    }
}

impl App {
    /// What the screen that's up is called.
    pub fn screen_name(&self) -> &'static str {
        match self.page {
            Page::Read if self.shelf != Shelf::Inbox => "A list of mail",
            Page::Read if !self.search.text.trim().is_empty() => "Search",
            Page::Read if self.open.is_some() => "Reading a message",
            Page::Read => "the inbox",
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
            Page::Feeds => "Feeds",
            Page::Dev => "Developer",
            Page::Places => "Folders",
            Page::Guard => "Privacy",
            Page::Quit => "Unsubscribe",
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
        let Some(shot) = &w.shot else {
            tx.open_url(&link).ok();
            self.wish = None;
            return;
        };
        tx.copy_formats_then(ClipboardOffer::new().mime("image/png", shot.now.png()), move |s: &mut Self, went, tx| match went {
            Ok(()) => {
                tx.open_url(&link).ok();
                s.wish = None;
            }
            Err(_) => s.say("The picture couldn’t be copied. Try again, or take it out"),
        });
    }

    /// Takes a picture of the screen behind the card, with everything but Letters' own words covered.
    pub fn shoot(&mut self, tx: &mut Tx) {
        let Some(w) = &mut self.wish else { return };
        w.away = true;
        // Gone at once, or the picture has it fading away.
        tx.settle();
        // Where things are both before and after, in case mail comes in and moves them between.
        tx.read_elements(|_: &mut Self, before, tx| {
            let mut parts = crate::shy::parts(before);
            tx.capture_frame(move |s: &mut Self, shot, tx| {
                let Ok(shot) = shot else {
                    if let Some(w) = &mut s.wish {
                        w.away = false;
                    }
                    return s.say("The picture couldn’t be taken");
                };
                tx.read_elements(move |s: &mut Self, after, _| {
                    parts.extend(crate::shy::parts(after));
                    let Some(w) = &mut s.wish else { return };
                    w.away = false;
                    w.shot = crate::shy::covered(&shot, &parts).map(Shot::new);
                });
            });
        });
    }
}

/// The picture, to mark by dragging, and what can be done with it.
fn picture(app: &App, t: &Theme, shot: &Shot) -> El {
    let (w, h) = (shot.now.w as f32, shot.now.h as f32);
    // Settings may be smaller than the main window, and the picture is as large as its window.
    let tall = app.space.get().1.min(h);
    let k = (676.0 / w).min((tall - 420.0).max(110.0) / h).min(1.0);
    let mut p = el().key("wish-picture").role("img").label("The picture. Drag on it to mark a part").size(w * k, h * k).radius(6.0).test_id(crate::shy::PICTURE).pixels(&shot.pixels).cursor(rune::Cursor::Crosshair)
        .on_drag(|s: &mut App, d: &mut Drag, _: &mut Tx| {
            let Some(shot) = s.wish.as_mut().and_then(|w| w.shot.as_mut()) else { return };
            let k = shot.now.w as f32 / d.w.max(1.0);
            let (a, b) = ((d.start_x * k, d.start_y * k), (d.x * k, d.y * k));
            shot.drag = Some((a, b));
            if d.phase == Phase::Up {
                shot.drag = None;
                shot.mark(a, b);
            }
        });
    if let Some((a, b)) = shot.drag {
        let r = el().size((a.0 - b.0).abs() * k, (a.1 - b.1).abs() * k).pin(Some(a.0.min(b.0) * k), Some(a.1.min(b.1) * k), None, None);
        p = p.child(if shot.covering { r.fill(Color::srgb(0x0080_8080)) } else { r.border(2.0, Color::srgb(RED)) });
    }
    let tool = |key: &'static str, name: &'static str, covering: bool| crate::pages::choice(t, key.into(), "radio", name.into(), name, shot.covering == covering).on_press(move |s: &mut App| if let Some(p) = s.wish.as_mut().and_then(|w| w.shot.as_mut()) { p.covering = covering });
    col().w_full().gap(9.0)
        .child(row().w_full().justify_center().child(el().px(1.0).py(1.0).radius(7.0).fill(t.edge).child(p)))
        .child(row().w_full().gap(6.0).items_center()
            .child(crate::pages::choices(t, vec![tool("wish-mark", "Mark a Part", false), tool("wish-cover", "Cover More", true)]))
            .child(el().grow(1.0))
            .child(button(t, "wish-over", "Start Over", false).on_press(|s: &mut App| if let Some(p) = s.wish.as_mut().and_then(|w| w.shot.as_mut()) { *p = Shot::new(p.clean.clone()) }))
            .child(button(t, "wish-no-picture", "Remove Picture", false).on_press(|s: &mut App| if let Some(w) = &mut s.wish { w.shot = None })))
}

pub fn view(app: &App, t: &Theme, in_settings: bool) -> Option<El> {
    let w = app.wish.as_ref().filter(|w| w.in_settings == in_settings && !w.away)?;
    let field = || el().w_full().px(12.0).radius(8.0).fill(t.field);
    let card = col().key("wish").role("dialog").label("Suggest a change").w(if w.shot.is_some() { 720.0 } else { 480.0 }).px(22.0).py(20.0).gap(12.0).radius(16.0).fill(t.bg).border(1.0, t.edge).shadow(12.0, 40.0, t.shadow)
        .child(row().gap(10.0).items_center().child(icon(&icons::ASK, 20.0).color(t.accent)).child(text(if w.crashed { "Letters closed by itself last time".into() } else { format!("Suggest something for {}", w.screen) }).font(font(16.5, 700.0)).color(t.text).truncate().min_w(0.0)))
        .child(row().child(crate::pages::choices(t, Kind::EACH.map(|(k, name, id)| crate::pages::choice(t, id.into(), "radio", name.into(), name, w.kind == k).on_press(move |s: &mut App| if let Some(w) = s.wish.as_mut() { w.kind = k })).into())))
        .child(field().h(38.0).items_center().child(text_input(&w.title, font(14.0, 500.0)).key("wish-title").label("What you’d like, in a few words").placeholder("What you’d like, in a few words", t.faint)
            .on_edit(|s: &mut App| &mut s.wish.get_or_insert_default().title).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().w_full().h_full()
            .on_submit(|s: &mut App, tx: &mut Tx| s.send_wish(tx))))
        .child(field().py(10.0).h(if w.shot.is_some() { 62.0 } else { 120.0 }).child(text_input(&w.more, leaded(13.5, 400.0, 20.0)).key("wish-more").label("More about it").placeholder("More about it, if you like. Leave out anything private: everyone can read these.", t.faint)
            .on_edit(|s: &mut App| &mut s.wish.get_or_insert_default().more).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full()))
        .child(match &w.shot {
            Some(shot) => picture(app, t, shot),
            None => row().child(button(t, "wish-shoot", "Add a Picture of This Screen", false).on_press(|s: &mut App, tx: &mut Tx| s.shoot(tx))),
        })
        .child(soft(t, if w.crashed {
            "Would you like to report it? This is all that would be sent. It says where in Letters it happened, and nothing from your mail. Change it however you like, and look it over again on GitHub before you send it."
        } else if w.shot.is_some() {
            "Letters covered everything that isn’t its own. Look it over, and cover anything else you want kept private. Continuing copies the picture and opens GitHub, where you press ⌘V to paste it."
        } else {
            "It opens on GitHub for you to look over and send, which takes a free GitHub account. It has what you typed, this screen’s name, and which Letters and macOS you have. Nothing from your mail."
        }))
        .child(row().w_full().gap(8.0)
            .child(button(t, "wish-send", if w.shot.is_some() { "Copy Picture and Continue" } else { "Continue on GitHub" }, true).on_press(|s: &mut App, tx: &mut Tx| s.send_wish(tx)))
            .child(button(t, "wish-all", "See What Others Asked", false).on_press(|_: &mut App, tx: &mut Tx| { tx.open_url(HOME).ok(); }))
            .child(button(t, "wish-close", "Cancel", false).on_press(|s: &mut App| s.wish = None)));
    Some(el().key("wish-behind").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().fill(rune::Color::srgba(0x0000_0059)).role("presentation").child(card.modal(true, |s: &mut App| s.wish = None)))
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
