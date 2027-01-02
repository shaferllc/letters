//! What the pages for tools look like: a banner with a picture for each, and the drawn things on them, such as
//! tickets, receipts, the month ahead and a page of each kind of file.

use rune::{Color, El, Icon, LocalTime, col, el, icon, row, text};

use crate::app::App;
use crate::cal::midnight;
use crate::theme::{Theme, font, icons, leaded};

const WHITE: Color = Color::WHITE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Money,
    Trips,
    Files,
    Privacy,
    Dev,
    Room,
    Mind,
    Plans,
}

/// A banner's two colors. White reads on all of them.
const fn colors(s: Scene) -> (u32, u32) {
    match s {
        Scene::Money => (0x1A7A56, 0x0F5661),
        Scene::Trips => (0x2468B8, 0x3A3A94),
        Scene::Files => (0x6D48C4, 0x452C93),
        Scene::Privacy => (0x22744A, 0x134F4D),
        Scene::Dev => (0x3F4C62, 0x1E2735),
        Scene::Room => (0x98560F, 0x74351A),
        Scene::Mind => (0xA0437F, 0x533AA2),
        Scene::Plans => (0xB5432F, 0x8A2747),
    }
}

fn bar(w: f32, h: f32, c: Color) -> El {
    el().size(w, h).radius(h / 2.0).fill(c)
}

/// How wide what's on a page is, when the page is at most `most` wide with what's around it.
pub fn room(app: &App, most: f32) -> f32 {
    // The line beside the sidebar takes a little too.
    (app.space.get().0 - crate::shape::side_w(app) - 1.0).min(most) - 64.0
}

/// The top of a page: its name, what there is to say about it, and its picture.
pub fn top(app: &App, scene: Scene, name: &str, said: impl Into<String>) -> El {
    let (a, b) = colors(scene);
    let w = room(app, 760.0);
    crate::lively::watches(row(), w, 112.0).key("hero").hover_group().w_full().min_h(112.0).radius(16.0).clip_rounded(16.0).gradient(Color::srgb(a), Color::srgb(b)).items_center().mb(4.0)
        .child(col().grow(1.0).min_w(0.0).pl(22.0).pr(12.0).py(18.0).gap(4.0)
            .child(text(name.to_string()).font(font(13.0, 600.0)).color(WHITE.alpha(0.92)))
            .child(text(said.into()).role("heading").font(leaded(23.0, 750.0, 29.0)).color(WHITE).wrap().w_full()))
        .children((w >= 520.0).then(|| crate::lively::leans(app, el().size(216.0, 112.0).a11y_hidden(), 1).child(art(scene).group_scale(1.07).group_motion(rune::Spring::new(0.35, 0.45), rune::Spring::new(0.35, 0.1)))))
}

fn sheet(x: f32, y: f32, w: f32, h: f32, turn: f32) -> El {
    el().pin(Some(x), Some(y), None, None).size(w, h).radius(8.0).fill(WHITE).shadow(5.0, 16.0, Color::srgba(0x00000040)).rotate(turn)
}

fn round(x: f32, y: f32, s: f32, glyph: &'static Icon, fill: Color, c: Color) -> El {
    el().pin(Some(x), Some(y), None, None).size(s, s).radius(s / 2.0).center().fill(fill).shadow(3.0, 10.0, Color::srgba(0x00000033)).child(icon(glyph, s * 0.56).color(c))
}

fn art(scene: Scene) -> El {
    let (_, low) = colors(scene);
    let ink = Color::srgb(low);
    let pale = |a: f32| ink.alpha(a);
    let all = el().size(216.0, 112.0);
    match scene {
        Scene::Money => {
            let bill = |x: f32, y: f32, turn: f32| sheet(x, y, 74.0, 96.0, turn).child(col().px(11.0).pt(12.0).gap(7.0)
                .child(bar(32.0, 5.0, pale(0.7))).child(bar(50.0, 4.0, pale(0.22))).child(bar(44.0, 4.0, pale(0.22))).child(bar(50.0, 4.0, pale(0.22)))
                .child(row().w(52.0).mt(4.0).child(bar(16.0, 5.0, pale(0.35))).child(el().grow(1.0)).child(bar(22.0, 7.0, ink))));
            all.child(bill(26.0, 30.0, -0.13)).child(bill(74.0, 18.0, -0.02)).child(round(138.0, 42.0, 48.0, &icons::MONEY, WHITE, ink))
        }
        Scene::Trips => {
            // A way over the hills, with a plane on it.
            all.children((0..9).map(|i| {
                let a = i as f32 / 8.0;
                el().pin(Some(16.0 + a * 150.0), Some(78.0 - (a * std::f32::consts::PI).sin() * 42.0), None, None).size(5.0, 5.0).radius(2.5).fill(WHITE.alpha(0.35 + a * 0.4))
            })).child(round(2.0, 72.0, 24.0, &icons::MAP, WHITE, ink)).child(round(158.0, 50.0, 46.0, &icons::PLANE, WHITE, ink))
        }
        Scene::Files => all
            .child(el().pin(Some(20.0), Some(30.0), None, None).rotate(-0.12).child(page_of("budget.xlsx", 62.0, 78.0)))
            .child(el().pin(Some(70.0), Some(20.0), None, None).child(page_of("lease.pdf", 62.0, 78.0)))
            .child(el().pin(Some(122.0), Some(30.0), None, None).rotate(0.11).child(page_of("porch.png", 62.0, 78.0))),
        Scene::Privacy => all.child(el().pin(Some(66.0), Some(4.0), None, None).size(104.0, 104.0).radius(52.0).fill(WHITE.alpha(0.13))).child(el().pin(Some(80.0), Some(18.0), None, None).size(76.0, 76.0).radius(38.0).fill(WHITE.alpha(0.2))).child(round(94.0, 32.0, 48.0, &icons::SHIELD, WHITE, ink)),
        Scene::Dev => all.child(el().pin(Some(16.0), Some(20.0), None, None).size(184.0, 120.0).radius(10.0).fill(Color::srgb(0x0D121B)).border(1.0, WHITE.alpha(0.16)).child(col().px(13.0).pt(12.0).gap(9.0)
            .child(row().gap(5.0).children([0xFF5F57, 0xFEBC2E, 0x28C840].map(|c| el().size(7.0, 7.0).radius(3.5).fill(Color::srgb(c)))))
            .children([(0x6FD08F, 46.0, 62.0), (0x8DB4FF, 30.0, 92.0), (0xFF8D84, 58.0, 40.0), (0x6FD08F, 24.0, 74.0)].map(|(c, a, b)| row().gap(7.0).child(bar(a, 5.0, Color::srgb(c))).child(bar(b, 5.0, WHITE.alpha(0.25))))))),
        Scene::Room => all.children([(18.0, 58.0, 0.30), (34.0, 42.0, 0.5), (50.0, 26.0, 0.75)].map(|(x, y, a)| el().pin(Some(x), Some(y), None, None).size(92.0, 46.0).radius(9.0).fill(WHITE.alpha(a)))).child(round(138.0, 36.0, 50.0, &icons::BAG, WHITE, ink)),
        Scene::Mind => all.child(sheet(14.0, 20.0, 124.0, 30.0, 0.0).child(row().h_full().px(11.0).items_center().child(bar(92.0, 5.0, pale(0.35)))))
            .child(sheet(58.0, 60.0, 140.0, 40.0, 0.0).child(col().px(11.0).pt(10.0).gap(6.0).child(bar(112.0, 5.0, pale(0.6))).child(bar(78.0, 5.0, pale(0.6))))).child(round(22.0, 62.0, 30.0, &icons::ASK, WHITE, ink)),
        Scene::Plans => all.children([(18.0, 3), (78.0, 2), (138.0, 1)].map(|(x, n)| col().pin(Some(x), Some(20.0), None, None).size(52.0, 110.0).px(5.0).pt(6.0).gap(5.0).radius(8.0).fill(WHITE.alpha(0.2)).children((0..n).map(|i| el().size(42.0, 22.0).radius(5.0).fill(WHITE).center().child(bar([28.0, 20.0, 24.0][i], 4.0, pale(0.5))))))),
    }
}

// The first screen

/// Beside setting up: what Letters is, with the window drawn in the colors it will have.
pub fn greeting(app: &App, t: &Theme, w: f32) -> El {
    let first = app.accounts.is_empty();
    let (a, b) = (0x4057C9, 0x6A2FA0);
    let (name, about) = if first { ("Mail that sorts itself out", "Everything in its place before you look.") } else { ("All your mail, one list", "Each mailbox keeps its own color.") };
    let point = |glyph: &'static Icon, said: &'static str| row().w_full().gap(12.0).items_center()
        .child(el().size(32.0, 32.0).radius(10.0).center().fill(WHITE.alpha(0.17)).child(icon(glyph, 18.0).color(WHITE)))
        .child(text(said).font(leaded(14.0, 550.0, 20.0)).color(WHITE).wrap().grow(1.0).min_w(0.0));
    let tall = app.space.get().1;
    let p = &app.prefs;
    let art = w * 0.86;
    let leans = crate::lively::leans;
    crate::lively::watches(col(), w, tall).w(w).h_full().clip_rounded(0.0).gradient(Color::srgb(a), Color::srgb(b)).window_drag()
        .child(el().pin(Some(-w * 0.3), Some(tall * 0.5), None, None).size(w * 1.2, w * 1.2).radius(w * 0.6).fill(WHITE.alpha(0.05)))
        .child(el().pin(Some(w * 0.35), Some(tall * 0.64), None, None).size(w, w).radius(w * 0.5).fill(WHITE.alpha(0.05)))
        .child(col().w_full().px(40.0).pt((tall * 0.11).max(56.0)).gap(8.0)
            .child(text(name).role("heading").font(leaded(31.0, 780.0, 37.0)).color(WHITE).wrap().w_full())
            .child(text(about).font(leaded(15.0, 500.0, 22.0)).color(WHITE).wrap().w_full())
            .child(col().w_full().gap(12.0).mt(16.0)
                .child(point(&icons::SHIELD, "You say who gets in. Junk stays out."))
                .child(point(&icons::SUN, "Bills, trips and packages, found for you"))
                .child(point(&icons::KEY, "Your mail stays on this Mac"))))
        .children((tall >= 600.0).then(|| leans(app, el().pin(Some(w * 0.2), Some((tall * 0.11).max(56.0) + 268.0), None, None), 2).rotate(-0.035).a11y_hidden()
            .child(crate::show::mini(t, art, art * 0.66, crate::show::Rows::of(p)).shadow(14.0, 40.0, Color::srgba(0x00000066)))))
}

// Today

/// The sky over Today: its two colors, which white reads on, and the sun or the moon.
pub const fn sky(hour: u32) -> (u32, u32, u32) {
    match hour {
        5..=7 => (0x46589E, 0xA44B3F, 0xFFD9A0),
        8..=16 => (0x1F6BB8, 0x2A5499, 0xFFE9A8),
        17..=19 => (0x4A3B86, 0xA8442F, 0xFFC27A),
        _ => (0x0B1233, 0x2F3C77, 0xF3F1E2),
    }
}

/// The top of Today: the day over a desert at this hour, with what there is to do in it.
pub fn day(app: &App, at: i64, date: String, said: String, under: Option<El>) -> El {
    let hour = LocalTime::at(at * 1000).hour;
    let (a, b, light) = sky(hour);
    let w = room(app, 760.0);
    let dark = Color::srgb(0x0B1026);
    let hill = |x: f32, y: f32, s: f32, c: Color| el().pin(Some(w * x), Some(y), None, None).size(w * s, w * s).radius(w * s / 2.0).fill(c);
    let night = !(5..20).contains(&hour);
    let leans = crate::lively::leans;
    crate::lively::watches(el(), w, 140.0).key("day").w_full().radius(18.0).clip_rounded(18.0).gradient(Color::srgb(a), Color::srgb(b))
        .child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden()
            .children(night.then(|| el().pin(Some(0.0), Some(0.0), None, None).children((0..22).map(|i| {
                let s = 1.4 + (i % 3) as f32 * 0.6;
                el().pin(Some(w * (i * 73 % 100) as f32 / 100.0), Some((i * 41 % 90) as f32), None, None).size(s, s).radius(s / 2.0).fill(WHITE.alpha(0.55))
            }))))
            .child(leans(app, el().pin(None, Some(6.0), Some(28.0), None), 0).size(84.0, 84.0).radius(42.0).fill(Color::srgb(light).alpha(0.14)))
            .child(leans(app, el().pin(None, Some(24.0), Some(46.0), None), 0).size(48.0, 48.0).radius(24.0).fill(Color::srgb(light)))
            .child(leans(app, hill(0.42, 92.0, 0.9, dark.alpha(0.16)), 1))
            .child(leans(app, hill(-0.25, 118.0, 1.1, dark.alpha(0.16)), 2)))
        .child(col().w_full().px(24.0).pt(20.0).pb(if under.is_some() { 14.0 } else { 22.0 }).gap(5.0)
            .child(text(date).font(font(13.5, 650.0)).color(WHITE))
            .child(text(said).key("headline").role("heading").font(leaded(28.0, 750.0, 35.0)).color(WHITE).wrap().w(w - 48.0 - 110.0))
            .children(under.map(|u| u.mt(14.0))))
}

/// A button on a banner.
pub fn on_banner(key: &str, name: &str, strong: bool) -> El {
    el().key(key.to_string()).role("button").label(name.to_string()).focusable(true).h(30.0).px(13.0).center().radius(8.0).fill(if strong { WHITE } else { WHITE.alpha(0.16) }).hover(WHITE.alpha(0.12)).press_scale(0.96)
        .child(text(name.to_string()).font(font(13.0, 650.0)).color(if strong { Color::srgb(0x1B2A55) } else { WHITE }))
}

/// A heading with its picture on a color of its own.
pub fn part(t: &Theme, glyph: &'static Icon, c: u32, name: &str) -> El {
    row().w_full().gap(9.0).items_center().mt(20.0).mb(2.0)
        .child(el().size(26.0, 26.0).radius(8.0).center().fill(Color::srgb(c)).child(icon(glyph, 16.0).color(WHITE)))
        .child(text(name.to_string()).role("heading").font(font(15.0, 700.0)).color(t.text).grow(1.0))
}

/// Lines on a card with a little of a color in it.
pub fn tinted(t: &Theme, c: u32, group: El) -> El {
    el().w_full().radius(12.0).clip_rounded(12.0).fill(Color::srgb(c).alpha(if t.dark { 0.13 } else { 0.055 })).child(group)
}

/// What's next, where a message would be while none is open.
pub fn next(app: &App, t: &Theme) -> Option<El> {
    let (w, h) = app.space.get();
    if app.shelf != crate::app::Shelf::Inbox || h < 620.0 || w < 1060.0 || app.tour.offered {
        return None;
    }
    let now = crate::app::now();
    let card = |key: String, pic: El, name: String, about: String, label: String| {
        row().key(key).role("button").label(label).focusable(true).w_full().px(12.0).py(10.0).gap(12.0).items_center().radius(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).hover(t.hover).press_scale(0.985)
            .child(pic)
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(name).font(font(13.5, 650.0)).color(t.text).truncate().w_full())
                .child(text(about).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
    };
    let mut all: Vec<El> = Vec::new();
    if let Some(b) = app.agenda.coming.iter().find(|b| !b.whole && b.ends > now && b.starts < now + 86_400) {
        let (b2, said) = (b.clone(), if b.starts <= now { "On now".to_string() } else { crate::agenda::said(b.starts, b.ends, false) });
        all.push(card("next-event".into(), leaf(t, b.starts, crate::agenda::hue(b), 38.0), b.title.clone(), said.clone(), format!("{}, {said}", b.title)).on_press(move |s: &mut App, tx: &mut rune::Tx| {
            s.open_agenda(tx);
            s.look_at_event(&b2);
        }));
    }
    for (i, s) in app.today.soon.iter().take(2).enumerate() {
        let (id, day) = (s.id, s.day(now));
        all.push(card(format!("next-soon-{i}"), leaf(t, now + s.days * 86_400, Color::srgb(if s.bill { 0x1A7A56 } else { 0x2468B8 }), 38.0), s.title.clone(), format!("{day} · {}", s.about), format!("{}, {day}", s.title)).on_press(move |a: &mut App, tx: &mut rune::Tx| a.open_task(id, tx)));
    }
    for (i, m) in app.today.waiting.iter().take(2).enumerate() {
        let id = m.id;
        all.push(card(format!("next-waiting-{i}"), crate::ui::avatar(app, &m.address, &m.name, false, 38.0), m.name.clone(), format!("Waiting on you · {}", m.subject), format!("{} is waiting on you", m.name)).on_press(move |a: &mut App, tx: &mut rune::Tx| a.open_task(id, tx)));
    }
    if all.is_empty() {
        return None;
    }
    Some(col().w(360.0).gap(8.0).mt(14.0)
        .child(text("Up next").role("heading").font(font(13.0, 700.0)).color(t.soft).pl(2.0)).children(all))
}

// Files

/// What a kind of file is marked with.
fn mark_of(name: &str) -> (Color, String) {
    let end = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let c = match end.as_str() {
        "pdf" => 0xC0392B,
        "xls" | "xlsx" | "csv" | "numbers" => 0x1F7A4D,
        "ppt" | "pptx" | "key" => 0xB8500F,
        "doc" | "docx" | "pages" | "txt" | "rtf" | "md" | "odt" => 0x2A62D6,
        _ if crate::shelf::Sort::of(name) == crate::shelf::Sort::Pictures => 0x8A3FB5,
        _ => 0x55627A,
    };
    (Color::srgb(c), if end.is_empty() { "FILE".into() } else { end.chars().take(4).collect::<String>().to_uppercase() })
}

/// A drawn page of the kind a file is. It isn't what's in the file, which stays with the mail service until it's opened.
pub fn page_of(name: &str, w: f32, h: f32) -> El {
    let (c, end) = mark_of(name);
    let u = w / 62.0;
    let gray = Color::srgb(0xC9D0DB);
    let inside = match end.as_str() {
        "XLS" | "XLSX" | "CSV" | "NUMB" => col().px(7.0 * u).pt(9.0 * u).gap(2.0 * u).children((0..5).map(|r| row().gap(2.0 * u).children((0..3).map(move |i| el().size(14.6 * u, 7.0 * u).radius(1.0 * u).fill(if r == 0 { c.alpha(0.7) } else if i == 0 { c.alpha(0.22) } else { gray.alpha(0.5) }))))),
        "PPT" | "PPTX" | "KEY" => col().px(7.0 * u).pt(12.0 * u).gap(6.0 * u).child(el().size(48.0 * u, 26.0 * u).radius(3.0 * u).fill(c.alpha(0.3)).center().child(bar(26.0 * u, 4.0 * u, c))).child(bar(34.0 * u, 3.0 * u, gray)),
        _ if crate::shelf::Sort::of(name) == crate::shelf::Sort::Pictures => el().w_full().h_full().clip_rounded(5.0 * u).gradient(Color::srgb(0x9CCBF2), Color::srgb(0xF6DCC2))
            .child(el().pin(Some(40.0 * u), Some(11.0 * u), None, None).size(11.0 * u, 11.0 * u).radius(5.5 * u).fill(Color::srgb(0xFFF1B8)))
            .child(el().pin(Some(-16.0 * u), Some(40.0 * u), None, None).size(60.0 * u, 60.0 * u).radius(30.0 * u).fill(Color::srgb(0x9A8AB8)))
            .child(el().pin(Some(18.0 * u), Some(48.0 * u), None, None).size(70.0 * u, 70.0 * u).radius(35.0 * u).fill(Color::srgb(0x6B5B8E))),
        _ => col().px(8.0 * u).pt(11.0 * u).gap(5.0 * u).child(bar(28.0 * u, 4.0 * u, c.alpha(0.75))).children([46.0, 40.0, 44.0, 32.0].map(|w| bar(w * u, 3.0 * u, gray))),
    };
    el().size(w, h).radius(5.0 * u).clip_rounded(5.0 * u).fill(WHITE).border(1.0, Color::srgba(0x1020401F)).a11y_hidden().child(inside)
        .child(row().pin(Some(5.0 * u), None, None, Some(5.0 * u)).h(13.0 * u).px(4.5 * u).center().radius(3.5 * u).fill(c).child(text(end).font(font(8.0 * u, 800.0)).color(WHITE)))
}

// Days, packages and money

/// A day torn off a calendar.
pub fn leaf(t: &Theme, at: i64, c: Color, size: f32) -> El {
    let d = LocalTime::at(at * 1000);
    col().size(size, size).radius(size * 0.22).clip_rounded(size * 0.22).fill(t.bg).border(1.0, t.edge).items_center().a11y_hidden()
        .child(el().w_full().h(size * 0.34).center().fill(c).child(text(crate::ui::month(d.month).to_uppercase()).font(font(size * 0.21, 750.0)).color(WHITE)))
        .child(el().grow(1.0).center().child(text(d.day.to_string()).font(font(size * 0.38, 700.0)).color(t.text)))
}

/// How far a package is, as the stops on its way.
pub fn way(t: &Theme, state: &str) -> El {
    let at = match state {
        "Delivered" => 3,
        "Out for delivery" => 2,
        "Ordered" => 0,
        _ => 1,
    };
    row().w_full().h(10.0).items_center().a11y_hidden().children((0..4).flat_map(|i| {
        let past = i <= at;
        let stop = el().size(if i == at { 10.0 } else { 7.0 }, if i == at { 10.0 } else { 7.0 }).radius(5.0).fill(if past { t.accent } else { t.faint.alpha(0.45) });
        (i > 0).then(|| el().grow(1.0).h(2.0).fill(if past { t.accent } else { t.faint.alpha(0.45) })).into_iter().chain([stop])
    }))
}

/// What's due on a day, for the month ahead.
pub struct Due {
    pub at: i64,
    pub cents: i64,
    pub name: String,
    /// One that comes by itself, such as a subscription.
    pub renews: bool,
}

/// What money goes out over the next 31 days, a bar for each day that has some.
pub fn month_ahead(app: &App, t: &Theme, hair: f32, all: &[Due]) -> Option<El> {
    const DAYS: i64 = 31;
    const TALL: f32 = 84.0;
    let today = midnight(crate::app::now());
    let days: Vec<i64> = (0..DAYS).map(|i| crate::agenda::plus(today, i)).collect();
    let on: Vec<Vec<&Due>> = days.iter().map(|d| all.iter().filter(|x| midnight(x.at) == *d && x.cents > 0).collect()).collect();
    let sum = |some: &[&Due], renews: bool| some.iter().filter(|x| x.renews == renews).map(|x| x.cents).sum::<i64>();
    let most = on.iter().map(|s| s.iter().map(|x| x.cents).sum::<i64>()).max().filter(|n| *n > 0)?;
    let whole: i64 = on.iter().flatten().map(|x| x.cents).sum();
    let (bill, renew) = if t.dark { (Color::srgb(0x4F86EE), Color::srgb(0xC9781F)) } else { (Color::srgb(0x2A62D6), Color::srgb(0xB8600B)) };
    let each = (room(app, 760.0) - 28.0) / DAYS as f32;
    let key = |c: Color, name: &str| row().gap(6.0).items_center().child(el().size(9.0, 9.0).radius(2.5).fill(c)).child(text(name.to_string()).font(font(12.0, 500.0)).color(t.soft));
    let columns = on.iter().enumerate().map(|(i, some)| {
        let d = LocalTime::at(days[i] * 1000);
        let (b, r) = (sum(some, false), sum(some, true));
        let high = |c: i64| (c as f32 / most as f32 * (TALL - 18.0)).max(if c > 0 { 5.0 } else { 0.0 });
        let told = format!("{} {}: {}", crate::ui::month(d.month), d.day, some.iter().map(|x| format!("{} {}", x.name, crate::subs::dollars(x.cents))).collect::<Vec<_>>().join(", "));
        let e = col().key(format!("ahead-{i}")).w(each).h(TALL + 20.0).items_center()
            .child(col().w_full().h(TALL).items_center().justify_end().gap(2.0)
                // Only the day with the most has its sum over it. The rest say theirs when pointed at.
                .children((b + r == most).then(|| text(crate::subs::dollars(most)).font(font(11.0, 650.0)).color(t.text)))
                .children((r > 0).then(|| el().size((each - 4.0).min(14.0), high(r)).radius(4.0).fill(renew)))
                .children((b > 0).then(|| el().size((each - 4.0).min(14.0), high(b)).radius(4.0).fill(bill))))
            .child(el().h(20.0).center().children((i == 0 || d.day % 5 == 0 && i > 2).then(|| text(if i == 0 { "Today".into() } else { d.day.to_string() }).font(font(11.0, if i == 0 { 650.0 } else { 450.0 })).color(if i == 0 { t.accent } else { t.soft }))));
        if some.is_empty() { e } else { e.label(told.clone()).help(told).radius(6.0).hover(t.hover) }
    });
    Some(col().w_full().px(14.0).pt(14.0).pb(8.0).gap(6.0).radius(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 }))
        .child(row().w_full().gap(14.0).items_center()
            .child(text(format!("{} {} in the next month", crate::subs::dollars(whole), match (all.iter().any(|x| !x.renews), all.iter().any(|x| x.renews)) { (true, false) => "in bills", (false, true) => "renews", _ => "going out" })).key("ahead").font(font(14.0, 650.0)).color(t.text).grow(1.0))
            .children((all.iter().any(|x| x.renews) && all.iter().any(|x| !x.renews)).then(|| row().gap(14.0).child(key(bill, "Bills")).child(key(renew, "Renewals")))))
        .child(row().w_full().children(columns).child(el().pin(Some(0.0), Some(TALL), None, None).size(each * DAYS as f32, hair).fill(t.edge))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_drawn_by_its_kind() {
        for (name, end) in [("a.PDF", "PDF"), ("b.xlsx", "XLSX"), ("photo.jpeg", "JPEG"), ("none", "FILE"), ("x.verylong", "VERY")] {
            assert_eq!(mark_of(name).1, end);
        }
    }

    #[test]
    fn white_reads_on_every_banner() {
        let lit = |c: u32| {
            let f = |v: u32| { let v = (v & 255) as f32 / 255.0; if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
            0.2126 * f(c >> 16) + 0.7152 * f(c >> 8) + 0.0722 * f(c)
        };
        for s in [Scene::Money, Scene::Trips, Scene::Files, Scene::Privacy, Scene::Dev, Scene::Room, Scene::Mind, Scene::Plans] {
            let (a, b) = colors(s);
            for c in [a, b] {
                assert!(1.05 / (lit(c) + 0.05) >= 4.9, "{s:?}");
            }
        }
        for h in 0..24 {
            let (a, b, _) = sky(h);
            assert!([a, b].iter().all(|c| 1.05 / (lit(*c) + 0.05) >= 4.9), "{h}");
        }
    }
}
