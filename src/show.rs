//! What Settings looks like: a front page with every part on it, a banner with a picture for each, small
//! windows drawn in the colors they'd have, and whole styles to put on with one press.

use rune::{Color, El, Icon, Tx, col, el, icon, row, text};

use crate::app::{App, plural};
use crate::pages::button;
use crate::prefs::Prefs;
use crate::settings::Pane;
use crate::theme::{ACCENTS, LOOKS, Theme, font, hue, icons, leaded, theme_of};

const WHITE: Color = Color::WHITE;

/// Each part's own two colors, top and bottom. White reads on all of them.
pub const fn colors(p: Pane) -> (u32, u32) {
    match p {
        Pane::Home => (0x4057C9, 0x6A2FA0),
        Pane::General => (0x3E5BC4, 0x2A3E93),
        Pane::Look => (0xB0358A, 0x6636B0),
        Pane::Mine => (0x2F6F8F, 0x3B3F9E),
        Pane::Accounts => (0x1A719E, 0x154E86),
        Pane::Reading => (0x2A62D6, 0x1C43A0),
        Pane::Writing => (0x7C47D1, 0x4C2BA0),
        Pane::Notices => (0xB5432F, 0x8A2747),
        Pane::Sorting => (0x1B7A5C, 0x125A62),
        Pane::Junk => (0x98560F, 0x74351A),
        Pane::Tidying => (0x1D747C, 0x1C5072),
        Pane::Rules => (0x505FC0, 0x3A3A8C),
        Pane::Privacy => (0x22744A, 0x134F4D),
        Pane::Claude => (0xA0437F, 0x533AA2),
        Pane::Activity => (0xA93A5C, 0x6D2A63),
        Pane::Keys => (0x4C5A70, 0x2B3546),
        Pane::Text => (0x2F3A4C, 0x141A25),
    }
}

/// A part's picture on its color, the way an app's icon is.
pub fn tile(p: Pane, glyph: &'static Icon, size: f32) -> El {
    let (a, b) = colors(p);
    el().size(size, size).radius(size * 0.28).clip_rounded(size * 0.28).center().gradient(Color::srgb(a), Color::srgb(b)).a11y_hidden().child(icon(glyph, size * 0.62).color(WHITE))
}

fn bar(w: f32, h: f32, c: Color) -> El {
    el().size(w, h).radius(h / 2.0).fill(c)
}

/// How tall the list's rows are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Rows {
    Compact,
    Usual,
    Roomy,
}

impl Rows {
    pub fn of(p: &Prefs) -> Self {
        if p.compact { Self::Compact } else if p.airy { Self::Roomy } else { Self::Usual }
    }
}

/// A Letters window, drawn small in a theme's own colors.
pub fn mini(t: &Theme, w: f32, h: f32, rows: Rows) -> El {
    let u = w / 200.0;
    let (each, gap) = match rows {
        Rows::Compact => (11.0 * u, 2.5 * u),
        Rows::Usual => (17.0 * u, 3.5 * u),
        Rows::Roomy => (22.0 * u, 5.5 * u),
    };
    let side = col().w(44.0 * u).h_full().fill(t.side).px(6.0 * u).pt(9.0 * u).gap(5.5 * u)
        .child(row().gap(2.5 * u).children([0xFF5F57, 0xFEBC2E, 0x28C840].map(|c| el().size(4.0 * u, 4.0 * u).radius(2.0 * u).fill(Color::srgb(c)))))
        .child(row().w_full().h(9.0 * u).px(3.0 * u).radius(3.0 * u).items_center().fill(t.accent.alpha(if t.dark { 0.25 } else { 0.16 })).child(bar(20.0 * u, 3.0 * u, t.accent)))
        .children([22.0, 16.0, 24.0, 14.0, 20.0].map(|n| bar(n * u, 3.0 * u, t.soft.alpha(0.55)).ml(3.0 * u)));
    let list = col().w(66.0 * u).h_full().clip_rounded(0.0).fill(t.list).px(5.0 * u).pt(9.0 * u).gap(gap).children((0..9).map(|i| {
        let on = i == 1;
        row().w_full().h(each).px(3.0 * u).gap(4.0 * u).items_center().radius(3.0 * u).fill(if on { t.accent.alpha(if t.dark { 0.22 } else { 0.13 }) } else { t.accent.alpha(0.0) })
            .child(el().size(each * 0.62, each * 0.62).radius(each * 0.18).fill(hue(i)))
            .child(col().gap(2.0 * u).child(bar([28.0, 33.0, 24.0][i % 3] * u, 3.0 * u, t.text.alpha(0.8)))
                .children((rows != Rows::Compact).then(|| bar([34.0, 26.0, 31.0][i % 3] * u, 2.2 * u, t.soft.alpha(0.55)))))
    }));
    let page = col().grow(1.0).h_full().fill(t.bg).px(9.0 * u).pt(12.0 * u).gap(5.0 * u)
        .child(bar(56.0 * u, 5.0 * u, t.text.alpha(0.9)))
        .child(bar(30.0 * u, 3.0 * u, t.soft.alpha(0.6)))
        .child(el().h(2.0 * u))
        .children([66.0, 70.0, 58.0, 68.0, 34.0].map(|n| bar(n * u, 2.6 * u, t.soft.alpha(0.5))))
        .child(el().h(2.0 * u))
        .child(el().size(28.0 * u, 10.0 * u).radius(3.0 * u).fill(t.accent));
    row().size(w, h).radius(6.0 * u.max(0.8)).clip_rounded(6.0 * u.max(0.8)).border(1.0, t.edge).fill(t.bg).a11y_hidden().items_start()
        .child(side).child(el().w(1.0).h_full().fill(t.edge)).child(list).child(el().w(1.0).h_full().fill(t.edge)).child(page)
}

/// The same window in light on one side and dark on the other.
fn split(look: &str, accent: &str, w: f32, h: f32, rows: Rows) -> El {
    el().size(w, h).clip_rounded(6.0)
        .child(mini(&theme_of(false, look, accent), w, h, rows))
        .child(el().pin(Some(w / 2.0), Some(0.0), None, None).size(w / 2.0, h).clip_rounded(0.0).child(el().pin(Some(-w / 2.0), Some(0.0), None, None).child(mini(&theme_of(true, look, accent), w, h, rows))))
}

/// Something picked by its picture.
fn pick(t: &Theme, key: String, label: String, name: &str, on: bool, picture: El) -> El {
    col().key(key).role("radio").checked(on).focus_selected(on).label(label).focusable(true).gap(7.0).items_center().px(5.0).pt(5.0).pb(7.0).radius(11.0)
        .border(2.0, if on { t.accent } else { t.accent.alpha(0.0) }).fill(if on { t.accent.alpha(if t.dark { 0.14 } else { 0.07 }) } else { t.accent.alpha(0.0) }).hover(t.hover).press_scale(0.97)
        .child(picture.shadow(1.0, 5.0, t.shadow.alpha(0.18)))
        .child(text(name.to_string()).font(font(12.5, if on { 650.0 } else { 500.0 })).color(if on { t.accent } else { t.text }))
}

fn shelf(name: &'static str, all: Vec<El>) -> El {
    row().role("radiogroup").label(name).focus_group().w_full().gap(6.0).flex_wrap().children(all)
}

/// Light, dark, every look, every color and each size of list, all as pictures.
pub fn looks(app: &App, t: &Theme, wide: f32) -> El {
    let p = &app.prefs;
    let rows = Rows::of(p);
    let head = |s: &str| text(s.to_string()).role("heading").font(font(13.0, 700.0)).color(t.soft).mt(12.0).pl(2.0);
    // As many across as there's room for, each as wide as that leaves.
    let each = |n: f32| ((wide - 6.0 * (n - 1.0)) / n - 14.0).clamp(84.0, 200.0);
    let (w3, w5) = (each(3.0), each(if wide < 560.0 { 3.0 } else { 5.0 }));
    let set = |change: fn(&mut Prefs, &str), v: &'static str| move |s: &mut App, tx: &mut Tx| s.prefer(|p| change(p, v), tx);
    col().w_full().gap(8.0)
        .child(head("Appearance"))
        .child(shelf("Appearance", [("system", "Match Mac"), ("light", "Light"), ("dark", "Dark")].map(|(v, name)| {
            let h = w3 * 0.6;
            let art = match v {
                "light" => mini(&theme_of(false, &p.look, &p.accent), w3, h, rows),
                "dark" => mini(&theme_of(true, &p.look, &p.accent), w3, h, rows),
                _ => split(&p.look, &p.accent, w3, h, rows),
            };
            pick(t, format!("theme-{v}"), format!("Appearance: {name}"), name, p.theme == v, art).on_press(set(|p, v| p.theme = v.into(), v))
        }).into()))
        .child(head("Look"))
        .child(shelf("Look", LOOKS.iter().map(|(v, name)| {
            pick(t, format!("look-{v}"), format!("Look: {name}"), name, p.look == *v, mini(&theme_of(t.dark, v, &p.accent), w5, w5 * 0.62, rows)).on_press(set(|p, v| p.look = v.into(), v))
        }).collect()))
        .child(head("Accent"))
        .child(shelf("Accent", ACCENTS.iter().map(|(v, name, light, night)| {
            let (on, c) = (p.accent == *v, Color::srgb(if t.dark { *night } else { *light }));
            col().key(format!("accent-{v}")).role("radio").checked(on).focus_selected(on).label(format!("Accent: {name}")).focusable(true).w(62.0).gap(5.0).items_center().py(6.0).radius(10.0).hover(t.hover).press_scale(0.94)
                .child(el().size(36.0, 36.0).radius(18.0).center().border(2.5, if on { c } else { c.alpha(0.0) })
                    .child(el().size(28.0, 28.0).radius(14.0).center().fill(c).children(on.then(|| icon(&icons::TICK, 15.0).color(if t.dark { Color::srgb(0x10131A) } else { WHITE })))))
                .child(text(*name).font(font(11.5, if on { 650.0 } else { 450.0 })).color(if on { t.text } else { t.soft }))
                .on_press(set(|p, v| p.accent = v.into(), v))
        }).collect()))
        .child(head("The list"))
        .child(shelf("List", [("compact", "Compact", Rows::Compact), ("comfortable", "Comfortable", Rows::Usual), ("roomy", "Roomy", Rows::Roomy)].map(|(v, name, r)| {
            pick(t, format!("rows-{v}"), format!("List: {name}"), name, rows == r, mini(t, w3, w3 * 0.6, r)).on_press(set(|p, v| (p.compact, p.airy) = (v == "compact", v == "roomy"), v))
        }).into()))
}

// Styles

/// A whole style: what it's called, what it's like, and what it changes. Only how Letters looks and feels.
pub struct Style {
    pub word: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub wear: fn(&mut Prefs),
}

fn plain(p: &mut Prefs) {
    let d = Prefs::default();
    (p.look, p.accent, p.motion, p.face) = (d.look, d.accent, d.motion, d.face);
    (p.compact, p.airy, p.sounds, p.size) = (d.compact, d.airy, d.sounds, d.size);
}

pub const STYLES: [Style; 4] = [
    Style { word: "calm", name: "Calm", about: "Paper, room to breathe, and nothing that moves", wear: |p| {
        plain(p);
        (p.look, p.accent, p.motion, p.airy) = ("paper".into(), "teal".into(), "none".into(), true);
    } },
    Style { word: "fast", name: "Fast", about: "Short rows, and as many as fit", wear: |p| {
        plain(p);
        (p.accent, p.compact, p.size) = ("graphite".into(), true, 13);
    } },
    Style { word: "cozy", name: "Cozy", about: "Desert colors, and large serif type", wear: |p| {
        plain(p);
        (p.look, p.face, p.size, p.airy) = ("desert".into(), "serif".into(), 16, true);
    } },
    Style { word: "bold", name: "Bold", about: "Midnight and violet, with sound", wear: |p| {
        plain(p);
        (p.theme, p.look, p.accent, p.motion, p.sounds) = ("dark".into(), "midnight".into(), "violet".into(), "all".into(), true);
    } },
];

impl App {
    /// Puts a style on, and keeps what was there for Undo.
    pub fn put_on(&mut self, name: &str, wear: impl FnOnce(&mut Prefs), tx: &mut Tx) {
        let mut new = self.prefs.clone();
        wear(&mut new);
        if new == self.prefs {
            return;
        }
        let was = self.prefs.clone();
        self.wear(new, name, tx);
        self.worn = Some((name.into(), was));
    }

    pub fn take_off(&mut self, tx: &mut Tx) {
        if let Some((_, was)) = self.worn.take() {
            self.prefer(|p| *p = was, tx);
        }
    }

    /// A look and a color that aren't the ones there now.
    fn surprise(&mut self, tx: &mut Tx) {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as usize / 1000);
        let other = |from: usize, all: usize, now: usize| (now + 1 + from % (all - 1)) % all;
        // High contrast is for who needs it, not for a surprise.
        let (looks, colors) = (LOOKS.len() - 1, ACCENTS.len());
        let (l, a) = (LOOKS.iter().position(|(w, _)| *w == self.prefs.look).unwrap_or(0), ACCENTS.iter().position(|(w, ..)| *w == self.prefs.accent).unwrap_or(0));
        let (l, a) = (LOOKS[other(n, looks, l.min(looks - 1))], ACCENTS[other(n / 7, colors, a)]);
        self.put_on(&format!("{} in {}", l.1, a.1), |p| (p.look, p.accent) = (l.0.into(), a.0.into()), tx);
    }
}

// The front page

/// How a part is set now, in a few words.
pub fn summary(app: &App, pane: Pane) -> String {
    let p = &app.prefs;
    let on = |b: bool, yes: &str, no: &str| if b { yes.to_string() } else { no.to_string() };
    let of = |all: &[(&str, &str)], v: &str| all.iter().find(|(w, _)| *w == v).map_or(String::new(), |(_, n)| (*n).to_string());
    match pane {
        Pane::Home => String::new(),
        Pane::General => on(p.home, "Opens on Today", "Opens on your mail"),
        Pane::Look => format!("{}, {}", of(&LOOKS, &p.look), ACCENTS.iter().find(|(w, ..)| *w == p.accent).map_or("", |(_, n, ..)| n)),
        Pane::Accounts => {
            let bad = app.in_sight().filter(|a| matches!(a.status, crate::app::Status::Denied)).count();
            if bad > 0 { format!("{} to sign in to", plural(bad, "account")) } else { plural(app.in_sight().count(), "account") }
        }
        Pane::Mine => match p.mine.len() { 0 => "As they come".into(), n => format!("{} arranged your way", plural(n, "place")) },
        Pane::Reading => format!("{} point type", p.size),
        Pane::Writing => format!("{} seconds to undo", p.wait),
        Pane::Notices => on(p.quiet, "Quiet at night", "Any time of day"),
        Pane::Sorting => plural(app.sorts().len(), "category").replace("categorys", "categories"),
        Pane::Junk => if !p.door { "Everyone gets in".into() } else if p.strict { "Only people you allow".into() } else { "People who’ve written".into() },
        Pane::Tidying => format!("{} of 4 on", [p.closes, p.finds_lists, p.expires, p.invites].iter().filter(|b| **b).count()),
        Pane::Rules => if app.rules.is_empty() { "None yet".into() } else { plural(app.rules.len(), "rule") },
        Pane::Privacy => on(p.lock.is_empty(), "Doesn’t lock", "Locks by itself"),
        Pane::Claude => if app.can_ask() { match p.thinker.as_str() { "mac" => "This Mac answers", "own" => "Your model answers", _ => "Claude answers" }.into() } else { "Off".into() },
        Pane::Activity => "What moved, and why".into(),
        Pane::Keys => "Every key there is".into(),
        Pane::Text => {
            let n = crate::sheet::changes(&Prefs::default(), p).len();
            if n == 0 { "All as they came".into() } else { format!("{n} changed by you") }
        }
    }
}

pub fn home(app: &App, t: &Theme, wide: f32, panes: &[(Pane, &'static str, &'static str, &'static Icon)]) -> El {
    let p = &app.prefs;
    let (a, b) = colors(Pane::Home);
    let art = (wide * 0.46).clamp(190.0, 330.0);
    let hero = row().key("hero").w_full().h(art * 0.62 + 34.0).radius(18.0).clip_rounded(18.0).gradient(Color::srgb(a), Color::srgb(b))
        .child(col().grow(1.0).min_w(0.0).h_full().pl(24.0).justify_center().gap(7.0)
            .child(text("Make it yours").role("heading").font(leaded(27.0, 750.0, 32.0)).color(WHITE).wrap().w_full())
            .child(text(format!("Letters {}", crate::updates::VERSION)).font(font(13.0, 550.0)).color(WHITE))
            .child(row().mt(8.0).child(el().key("surprise").role("button").label("Surprise Me").help("A new look and color. Undo brings yours back").focusable(true).h(32.0).px(15.0).center().radius(16.0).fill(WHITE).hover_scale(1.04).press_scale(0.95)
                .child(text("Surprise Me").font(font(13.0, 700.0)).color(Color::srgb(b))).on_press(|s: &mut App, tx: &mut Tx| s.surprise(tx)))))
        .child(el().w(art + 24.0).h_full().child(el().pin(Some(0.0), Some(24.0), None, None).child(mini(t, art, art * 0.68, Rows::of(p)).shadow(10.0, 30.0, Color::srgba(0x00000066)))));
    let worn = app.worn.as_ref().map(|(name, _)| {
        row().key("worn").w_full().px(16.0).py(9.0).gap(10.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.16 } else { 0.09 })).transition(crate::scene::arrives())
            .child(icon(&icons::TICK, 16.0).color(t.accent)).child(text(format!("Trying {name}")).font(font(13.5, 600.0)).color(t.text).grow(1.0).min_w(0.0).truncate())
            .child(button(t, "take-off", "Undo", false).h(26.0).on_press(|s: &mut App, tx: &mut Tx| s.take_off(tx)))
            .child(button(t, "keep-on", "Keep It", true).h(26.0).on_press(|s: &mut App| s.worn = None))
    });
    let head = |s: &str| text(s.to_string()).role("heading").font(font(15.0, 700.0)).color(t.text).mt(10.0).pl(2.0);
    let n = if wide >= 640.0 { 4.0 } else { 2.0 };
    let w = (wide - 10.0 * (n - 1.0)) / n;
    let styles = STYLES.iter().map(|s| {
        let mut as_worn = p.clone();
        (s.wear)(&mut as_worn);
        let on = as_worn == *p;
        let dark = match as_worn.theme.as_str() { "dark" => true, "light" => false, _ => t.dark };
        col().key(format!("style-{}", s.word)).role("button").label(format!("{}: {}", s.name, s.about)).focusable(true).w(w).radius(14.0).clip_rounded(14.0).fill(t.field.alpha(if t.dark { 0.07 } else { 0.05 })).border(2.0, if on { t.accent } else { t.accent.alpha(0.0) }).hover(t.hover).hover_scale(1.015).press_scale(0.98)
            .child(el().w_full().center().pt(10.0).child(mini(&theme_of(dark, &as_worn.look, &as_worn.accent), w - 24.0, (w - 24.0) * 0.56, Rows::of(&as_worn))))
            .child(col().w_full().px(12.0).pt(9.0).pb(11.0).gap(2.0)
                .child(text(s.name).font(font(14.0, 700.0)).color(t.text))
                .child(text(s.about).font(leaded(12.0, 400.0, 16.0)).color(t.soft).wrap().w_full()))
            .on_press(move |a: &mut App, tx: &mut Tx| a.put_on(s.name, s.wear, tx))
    });
    let m = if wide >= 640.0 { 3.0 } else { 2.0 };
    let w = (wide - 10.0 * (m - 1.0)) / m;
    let tiles = panes.iter().filter(|(p, ..)| *p != Pane::Home).map(|(pane, word, name, glyph)| {
        let pane = *pane;
        row().key(format!("tile-{word}")).role("button").label(format!("{name}: {}", summary(app, pane))).focusable(true).w(w).h(62.0).px(12.0).gap(12.0).items_center().radius(14.0).fill(t.field.alpha(if t.dark { 0.07 } else { 0.05 })).hover(t.hover).hover_scale(1.015).press_scale(0.98)
            .child(tile(pane, glyph, 38.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(*name).font(font(13.5, 650.0)).color(t.text).truncate().w_full())
                .child(text(summary(app, pane)).font(font(12.0, 450.0)).color(t.soft).truncate().w_full()))
            .on_press(move |s: &mut App, tx: &mut Tx| s.turn_pane(pane, tx))
    });
    col().w_full().gap(10.0).child(hero).children(worn)
        .child(head("Put on a style"))
        .child(row().w_full().gap(10.0).flex_wrap().children(styles))
        .child(head("Everything else"))
        .child(row().w_full().gap(10.0).flex_wrap().children(tiles))
}

// The banners

/// The top of a part: its name and what it's for on its own color, with a picture of it.
pub fn banner(app: &App, t: &Theme, pane: Pane, name: &str, wide: f32) -> El {
    let (a, b) = colors(pane);
    let about = match pane {
        Pane::Home => "",
        Pane::General => "How Letters starts, and where it shows",
        Pane::Look => "Press a picture, and that’s how it looks",
        Pane::Mine => "Your order, and only what you use",
        Pane::Accounts => "Your mailboxes, names and signatures",
        Pane::Reading => "Type, swipes and what opens next",
        Pane::Writing => "Before it goes, and after",
        Pane::Notices => "What’s worth a tap on the shoulder",
        Pane::Sorting => "When each kind comes in, and when it goes",
        Pane::Junk => "Who gets in, and what doesn’t",
        Pane::Tidying => "What puts itself away",
        Pane::Rules => "Mail that files itself",
        Pane::Privacy => "What stays on this Mac, which is nearly all of it",
        Pane::Claude => "Who answers, and what they’re asked for",
        Pane::Activity => "Everything that moved, and who moved it",
        Pane::Keys => "Hands on the keys, and nowhere else",
        Pane::Text => "All of it as JSON, to type, save and share",
    };
    let art = (wide >= 440.0).then(|| el().w(210.0).h_full().a11y_hidden().child(art(app, t, pane)));
    row().key("banner").w_full().h(118.0).radius(16.0).clip_rounded(16.0).gradient(Color::srgb(a), Color::srgb(b))
        .child(col().grow(1.0).min_w(0.0).h_full().pl(22.0).pr(8.0).justify_center().gap(4.0)
            .child(text(name.to_string()).role("heading").font(leaded(23.0, 750.0, 28.0)).color(WHITE).wrap().w_full())
            .child(text(about).font(leaded(13.0, 500.0, 18.0)).color(WHITE).wrap().w_full()))
        .children(art)
}

/// A card lying on a banner.
fn card(x: f32, y: f32, w: f32, h: f32, turn: f32) -> El {
    el().pin(Some(x), Some(y), None, None).size(w, h).radius(9.0).fill(WHITE).shadow(5.0, 16.0, Color::srgba(0x00000040)).rotate(turn)
}

fn art(app: &App, t: &Theme, pane: Pane) -> El {
    let p = &app.prefs;
    let (_, low) = colors(pane);
    let ink = Color::srgb(low);
    let pale = |a: f32| ink.alpha(a);
    let all = el().size(210.0, 118.0);
    let round = |x: f32, y: f32, s: f32, glyph: &'static Icon, fill: Color, c: Color| el().pin(Some(x), Some(y), None, None).size(s, s).radius(s / 2.0).center().fill(fill).shadow(3.0, 10.0, Color::srgba(0x00000033)).child(icon(glyph, s * 0.58).color(c));
    match pane {
        Pane::Home => all,
        Pane::Look => all.child(el().pin(Some(8.0), Some(26.0), None, None).rotate(-0.06).child(mini(&theme_of(false, &p.look, &p.accent), 128.0, 82.0, Rows::of(p)).shadow(5.0, 16.0, Color::srgba(0x00000055))))
            .child(el().pin(Some(72.0), Some(40.0), None, None).rotate(0.05).child(mini(&theme_of(true, &p.look, &p.accent), 128.0, 82.0, Rows::of(p)).shadow(5.0, 16.0, Color::srgba(0x00000055)))),
        // The menu bar with its count, as it's set.
        Pane::General => all.child(el().pin(Some(14.0), Some(26.0), None, None).size(182.0, 24.0).radius(7.0).fill(WHITE.alpha(0.94)).child(row().w_full().h_full().px(9.0).gap(8.0).items_center().justify_end()
                .children(p.menu_bar.then(|| row().gap(3.0).items_center().child(icon(&icons::SENT, 15.0).color(ink)).children((p.counts != "none").then(|| text("3").font(font(11.5, 700.0)).color(ink)))))
                .child(bar(12.0, 4.0, pale(0.4))).child(text("9:41").font(font(11.5, 600.0)).color(ink))))
            .child(el().pin(Some(112.0), Some(60.0), None, None).size(46.0, 46.0).radius(12.0).center().fill(WHITE).shadow(4.0, 12.0, Color::srgba(0x00000044)).child(icon(&icons::SENT, 28.0).color(ink)))
            .children((p.badge && p.counts != "none").then(|| el().pin(Some(146.0), Some(53.0), None, None).size(20.0, 20.0).radius(10.0).center().fill(Color::srgb(0xD3302B)).child(text("3").font(font(11.5, 700.0)).color(WHITE)))),
        Pane::Accounts => all.children(app.in_sight().take(4).enumerate().map(|(i, a)| {
            el().pin(Some(20.0 + i as f32 * 42.0), Some(33.0 + (i % 2) as f32 * 8.0), None, None).size(54.0, 54.0).radius(16.0).center().fill(WHITE).shadow(4.0, 12.0, Color::srgba(0x00000044)).child(crate::ui::avatar(app, &a.email, &app.my_name(&a.email), false, 46.0))
        })),
        // A message in the type it will have.
        Pane::Reading => all.child(card(22.0, 20.0, 170.0, 130.0, 0.03).child(col().px(14.0).pt(11.0).gap(5.0)
            .child(text("Dinner on the 5th?").font(crate::theme::read_in(&p.face, (p.size as f32).min(17.0))).color(Color::srgb(0x171B22)).truncate().w(142.0))
            .child(text("We have a table for six.").font(crate::theme::read_in(&p.face, (p.size as f32 - 1.0).min(16.0))).color(Color::srgb(0x5B6472)).truncate().w(142.0))
            .child(bar(120.0, 4.0, pale(0.18))).child(bar(96.0, 4.0, pale(0.18))))),
        Pane::Writing => all.child(card(20.0, 24.0, 132.0, 120.0, -0.05).child(col().px(14.0).pt(14.0).gap(7.0).children([88.0, 100.0, 72.0, 92.0].map(|w| bar(w, 4.5, pale(0.25))))))
            .child(el().pin(Some(132.0), Some(34.0), None, None).size(56.0, 56.0).radius(28.0).center().fill(WHITE).border(4.0, Color::srgb(0xC9B4F5)).child(text(format!("{}s", p.wait)).font(font(16.0, 750.0)).color(ink))),
        Pane::Notices => all.children([(14.0, 20.0, "Priya Raman", 0), (30.0, 62.0, "Your code is 482 913", 1)].map(|(x, y, s, i)| {
            row().pin(Some(x), Some(y), None, None).size(168.0, 36.0).px(8.0).gap(8.0).items_center().radius(11.0).fill(WHITE).shadow(4.0, 12.0, Color::srgba(0x00000040))
                .child(el().size(22.0, 22.0).radius(6.5).center().fill(if i == 0 { ink } else { Color::srgb(0x1B7A5C) }).child(icon(if i == 0 { &icons::PERSON } else { &icons::BELL }, 14.0).color(WHITE)))
                .child(text(s).font(font(11.5, 650.0)).color(Color::srgb(0x171B22)).truncate())
        })),
        Pane::Sorting => all.children([(0x2A62D6, 14.0, 16.0, 0.05), (0xB0358A, 84.0, 24.0, -0.06), (0x98560F, 30.0, 48.0, -0.04), (0x1B7A5C, 106.0, 56.0, 0.05), (0x6636B0, 52.0, 80.0, 0.03)].map(|(c, x, y, r)| {
            let c = Color::srgb(c);
            row().pin(Some(x), Some(y), None, None).size(88.0, 26.0).px(9.0).gap(7.0).items_center().radius(13.0).fill(WHITE).rotate(r).shadow(3.0, 9.0, Color::srgba(0x00000033)).child(el().size(10.0, 10.0).radius(5.0).fill(c)).child(bar(46.0, 5.0, c.alpha(0.45)))
        })),
        Pane::Junk => all.child(card(16.0, 30.0, 72.0, 52.0, -0.1).center().child(icon(&icons::SENT, 32.0).color(pale(0.75)))).child(card(116.0, 34.0, 72.0, 52.0, 0.08).center().child(icon(&icons::SENT, 32.0).color(pale(0.75))))
            .child(round(70.0, 66.0, 30.0, &icons::TICK, Color::srgb(0x1F8A5B), WHITE)).child(round(166.0, 72.0, 30.0, &icons::BLOCK, Color::srgb(0xC22B21), WHITE)),
        Pane::Tidying => all.children([(0.0, 0.10), (1.0, 0.04), (2.0, -0.03)].map(|(i, r): (f32, f32)| card(38.0 + i * 6.0, 18.0 + i * 11.0, 110.0, 44.0, r).child(row().px(11.0).pt(12.0).gap(8.0).child(el().size(18.0, 18.0).radius(5.0).fill(pale(0.3))).child(col().gap(5.0).child(bar(58.0, 4.5, pale(0.4))).child(bar(40.0, 4.0, pale(0.2)))))))
            .child(round(138.0, 58.0, 42.0, &icons::ARCHIVE, WHITE, ink)),
        Pane::Mine => all.children([(0.0, 104.0, -4.0), (1.0, 84.0, 9.0), (2.0, 118.0, 0.0)].map(|(i, w, x): (f32, f32, f32)| card(26.0 + x, 15.0 + i * 31.0, 150.0, 26.0, if i == 1.0 { 0.04 } else { 0.0 }).child(row().h_full().px(9.0).gap(9.0).items_center()
            .child(col().gap(2.5).children((0..3).map(|_| bar(10.0, 1.5, pale(0.45))))).child(bar(w - 24.0, 5.0, pale(0.4)))))),
        Pane::Rules => all.child(round(18.0, 38.0, 44.0, &icons::SENT, WHITE, ink)).child(el().pin(Some(70.0), Some(50.0), None, None).child(icon(&icons::CHEVRON, 20.0).color(WHITE))).child(round(92.0, 38.0, 44.0, &icons::RULES, WHITE, ink))
            .child(el().pin(Some(142.0), Some(50.0), None, None).child(icon(&icons::CHEVRON, 20.0).color(WHITE))).child(round(160.0, 40.0, 40.0, &icons::ARCHIVE, WHITE, ink)),
        Pane::Privacy => all.child(el().pin(Some(52.0), Some(8.0), None, None).size(102.0, 102.0).radius(51.0).fill(WHITE.alpha(0.14))).child(el().pin(Some(66.0), Some(22.0), None, None).size(74.0, 74.0).radius(37.0).fill(WHITE.alpha(0.2))).child(round(80.0, 36.0, 46.0, &icons::SHIELD, WHITE, ink)),
        Pane::Claude => all.child(card(14.0, 20.0, 124.0, 32.0, 0.0).child(row().h_full().px(11.0).items_center().child(bar(92.0, 5.0, pale(0.35)))))
            .child(card(58.0, 62.0, 138.0, 42.0, 0.0).child(col().px(11.0).pt(10.0).gap(6.0).child(bar(112.0, 5.0, pale(0.6))).child(bar(78.0, 5.0, pale(0.6))))).child(round(24.0, 62.0, 30.0, &icons::ASK, WHITE, ink)),
        Pane::Activity => all.child(row().pin(Some(18.0), Some(24.0), None, None).h(74.0).gap(7.0).items_end().children([26.0, 44.0, 34.0, 62.0, 40.0, 72.0, 50.0, 30.0, 58.0, 46.0].map(|h| el().size(11.0, h).radius(4.0).fill(WHITE.alpha(0.55 + h / 180.0))))),
        Pane::Keys => all.children([("E", 16.0, 18.0), ("S", 62.0, 18.0), ("⌘", 30.0, 62.0), ("K", 76.0, 62.0), ("Z", 126.0, 30.0)].map(|(k, x, y)| {
            el().pin(Some(x), Some(y), None, None).size(40.0, 38.0).radius(9.0).center().fill(WHITE).shadow(4.0, 1.0, Color::srgba(0x00000055)).child(text(k).font(font(17.0, 700.0)).color(ink))
        })),
        Pane::Text => {
            let code = |x: f32, parts: [(&'static str, u32); 3]| row().pl(x).children(parts.map(|(s, c)| text(s).font(font(12.0, 600.0).mono()).color(Color::srgb(c))));
            all.child(el().pin(Some(8.0), Some(16.0), None, None).size(192.0, 120.0).radius(10.0).fill(Color::srgb(0x0D121B)).border(1.0, WHITE.alpha(0.14)).child(col().px(13.0).pt(12.0).gap(4.0)
                .child(text("{").font(font(12.0, 600.0).mono()).color(Color::srgb(0x9EA5B1)))
                .child(code(12.0, [("\"listSize\"", 0x8DB4FF), (": ", 0x9EA5B1), (match Rows::of(p) { Rows::Compact => "\"compact\"", Rows::Roomy => "\"roomy\"", Rows::Usual => "\"comfortable\"" }, 0x6FD08F)]))
                .child(code(12.0, [("\"sounds\"", 0x8DB4FF), (": ", 0x9EA5B1), (if p.sounds { "true" } else { "false" }, 0xFFA45C)]))
                .child(text("}").font(font(12.0, 600.0).mono()).color(Color::srgb(0x9EA5B1)))))
        }
    }.opacity(if t.dark { 0.96 } else { 1.0 })
}

/// What a long swipe does each way, as it will look.
pub fn swipes(t: &Theme, p: &Prefs) -> El {
    let side = |does: &str, left: bool| {
        let (glyph, c, name): (&'static Icon, u32, &str) = match does {
            "archive" => (&icons::ARCHIVE, 0x1F7A4D, "Archive"),
            "delete" => (&icons::TRASH, 0xB3261E, "Delete"),
            "mark" => (&icons::UNREAD, 0x2A62D6, "Read"),
            "snooze" => (&icons::CLOCK, 0x98560F, "Snooze"),
            _ => (&icons::CLOSE, 0x5B6472, "Nothing"),
        };
        let words = text(name.to_string()).font(font(12.5, 700.0)).color(WHITE);
        let pic = icon(glyph, 18.0).color(WHITE);
        row().w_frac(0.5).h_full().px(18.0).gap(8.0).items_center().fill(Color::srgb(c)).children(if left { vec![pic, words] } else { vec![el().grow(1.0), words, pic] })
    };
    el().key("swipe-picture").w_full().h(64.0).clip_rounded(12.0).a11y_hidden()
        .child(row().w_full().h_full().child(side(&p.right, true)).child(side(&p.left, false)))
        .child(row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).items_center().justify_center()
            .child(row().w_frac(0.52).h(64.0).px(14.0).gap(11.0).items_center().fill(t.bg).border(1.0, t.edge).shadow(0.0, 12.0, Color::srgba(0x00000044))
                .child(el().size(32.0, 32.0).radius(9.0).center().fill(hue(1)).child(text("PR").font(font(12.0, 700.0)).color(WHITE)))
                .child(col().gap(6.0).child(bar(96.0, 5.0, t.text.alpha(0.75))).child(bar(128.0, 4.0, t.soft.alpha(0.5))))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_reads_on_every_banner() {
        let lit = |c: u32| {
            let part = |s: u32| {
                let v = ((c >> s) & 0xFF) as f32 / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        for p in crate::settings::every() {
            let (a, b) = colors(p);
            for c in [a, b] {
                let n = 1.05 / (lit(c) + 0.05);
                assert!(n >= 4.5, "{p:?}: {n:.1} on {c:06X}");
            }
        }
    }

    #[test]
    fn a_style_only_changes_how_it_looks() {
        const MAY: [&str; 8] = ["theme", "look", "accent", "motion", "face", "density", "sounds", "size"];
        // Whoever starts from anything ends up the same.
        let odd = Prefs { look: "contrast".into(), compact: true, size: 18, face: "mono".into(), sounds: true, wait: 30, ..Prefs::default() };
        for s in &STYLES {
            let mut new = odd.clone();
            (s.wear)(&mut new);
            assert!(crate::sheet::changes(&odd, &new).iter().all(|(n, ..)| MAY.contains(&n.kept)), "{}", s.name);
            assert!(new.wait == 30 && !(new.compact && new.airy));
        }
    }
}
