//! What moves and what's drawn: numbers that roll, highlights that glide, a message leaving, and
//! the desert that shows when there's nothing left to do.

use rune::{Color, El, LocalTime, LoopSpec, Spring, SpringPair, TextStyle, Transition, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::theme::{Theme, font, icons};

/// How long the envelope stays before it goes, in seconds.
const STAYS: f64 = 0.42;

/// A number whose digits roll when it changes: up when it grows, down when it shrinks.
pub fn rolling(n: usize, style: TextStyle, color: Color) -> El {
    let digits: Vec<char> = n.to_string().chars().collect();
    let many = digits.len();
    row().children(digits.into_iter().enumerate().map(move |(i, d)| {
        // Counted from the right, so the ones stay the ones when a digit is added.
        let place = many - i;
        el().key(format!("place-{place}")).child(
            text(d.to_string()).key(format!("digit-{d}")).font(style).color(color)
                .transition(Transition::offset(0.0, 9.0).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.32, 0.12), Spring::new(0.16, 0.0)))),
        )
    }))
}

/// The fill behind what's chosen. With the same name, it glides from the last one to the next.
pub fn glide(name: &str, fill: Color, radius: f32) -> El {
    el().key(format!("glide-{name}")).matched(format!("glide-{name}")).matched_in_place().matched_motion(Spring::new(0.28, 0.12))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius).fill(fill).a11y_hidden()
}

/// How a page comes in. The one before is gone at once, so they never show through each other.
pub fn arrives() -> Transition {
    Transition::asymmetric(
        Transition::offset(0.0, 8.0).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.26, 0.0), Spring::new(0.1, 0.0))),
        Transition::opacity().springs(SpringPair::new(Spring::NONE, Spring::NONE)),
    )
}

/// How a conversation comes into the list and leaves it.
pub fn row_moves() -> Transition {
    Transition::asymmetric(
        Transition::offset(0.0, -18.0).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.32, 0.1), Spring::new(0.2, 0.0))),
        Transition::offset(110.0, 0.0).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.3, 0.0), Spring::new(0.22, 0.0))),
    )
}

/// A message on its way: the sheet drops into an envelope, which then leaves.
pub fn flight(t: &Theme, n: usize) -> El {
    let paper = if t.dark { Color::srgb(0xF1F3F7) } else { Color::WHITE };
    el().key(format!("flight-{n}")).w_full().h_full().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().inert().a11y_hidden()
        .transition(Transition::asymmetric(
                Transition::scale(0.7).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.24, 0.2), Spring::new(0.2, 0.0))),
                Transition::offset(460.0, -330.0).combined(Transition::scale(0.35)).combined(Transition::opacity()).fade_last(0.4).springs(SpringPair::new(Spring::new(0.3, 0.0), Spring::new(0.5, 0.0))),
        ))
        .child(el().key(format!("envelope-{n}")).size(132.0, 92.0)
            .child(el().pin(Some(14.0), Some(4.0), None, None).size(104.0, 70.0).radius(6.0).fill(paper).shadow(2.0, 8.0, t.shadow)
                .transition(Transition::offset(0.0, -120.0).springs(SpringPair::new(Spring::new(0.38, 0.1), Spring::new(0.2, 0.0))))
                .key(format!("sheet-{n}"))
                .child(col().px(12.0).py(12.0).gap(7.0).children([66.0, 80.0, 48.0].into_iter().map(|w| el().size(w, 4.0).radius(2.0).fill(t.accent.alpha(0.3))))))
            .child(el().pin(Some(0.0), Some(24.0), None, None).size(132.0, 68.0).radius(10.0).fill(t.accent).shadow(6.0, 20.0, t.shadow).center()
                .child(icon(&icons::SENT, 30.0).color(t.on_accent))),
    )
}

/// A conversation put off: its card leaves the list with a clock on it.
pub fn asleep(t: &Theme, n: usize, name: &str, subject: &str, y: f32) -> El {
    row().key(format!("asleep-{n}")).pin(Some(252.0), Some(y), None, None).w(332.0).h(64.0).px(14.0).gap(12.0).items_center().inert().a11y_hidden()
        .radius(12.0).fill(t.bg).border(1.0, t.edge).shadow(6.0, 22.0, t.shadow)
        .transition(Transition::asymmetric(
            Transition::opacity().springs(SpringPair::new(Spring::new(0.12, 0.0), Spring::new(0.1, 0.0))),
            Transition::offset(-300.0, -60.0).combined(Transition::scale(0.3)).combined(Transition::opacity()).fade_last(0.4).springs(SpringPair::new(Spring::new(0.2, 0.0), Spring::new(0.45, 0.0))),
        ))
        .child(el().size(34.0, 34.0).radius(17.0).center().fill(t.accent).child(icon(&icons::CLOCK, 19.0).color(t.on_accent)))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(name.to_string()).font(font(13.0, 650.0)).color(t.text).truncate().w_full())
            .child(text(subject.to_string()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
}

/// How a conversation opens: out of the list, a little, and there almost at once.
pub fn opens() -> Transition {
    Transition::asymmetric(
        Transition::offset(-22.0, 0.0).combined(Transition::scale(0.985)).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.24, 0.0), Spring::NONE)),
        Transition::opacity().springs(SpringPair::new(Spring::NONE, Spring::NONE)),
    )
}

/// The sky, by the hour: its top, its bottom, the sun or moon, and whether there are stars.
fn sky(hour: i64) -> (u32, u32, u32, bool) {
    match hour {
        5..=7 => (0x5B6FB5, 0xFFC59B, 0xFFE9C2, false),
        8..=16 => (0x4C9BE8, 0xCFE9FB, 0xFFF3C4, false),
        17..=19 => (0x4A3B86, 0xFF9A62, 0xFFD98A, false),
        _ => (0x0B1233, 0x2F3C77, 0xF3F1E2, true),
    }
}

/// The desert floor, near to far, by the season.
fn ground(month: i64) -> [u32; 3] {
    match month {
        // Spring flowers after the winter rain.
        3..=4 => [0x4E7A43, 0x86A35B, 0xC7B667],
        5..=6 => [0x8A5A34, 0xB67B47, 0xD9A56B],
        // Green from the monsoon.
        7..=9 => [0x3F6B4B, 0x6E8E58, 0xB39363],
        10..=11 => [0x7A4A34, 0xA8663F, 0xCB8C5A],
        _ => [0x54506B, 0x7E6E83, 0xA98F95],
    }
}

fn saguaro(x: f32, foot: f32, tall: f32, color: Color) -> El {
    let w = tall * 0.17;
    let pill = |x: f32, y: f32, w: f32, h: f32| el().pin(Some(x), Some(y), None, None).size(w, h).radius(w.min(h) / 2.0).fill(color);
    let arm = w * 0.72;
    el().pin(Some(x), Some(foot - tall), None, None).size(tall, tall)
        .child(pill(tall * 0.42, 0.0, w, tall + w))
        .child(pill(tall * 0.12, tall * 0.32, arm, tall * 0.34))
        .child(pill(tall * 0.12, tall * 0.56, tall * 0.4, arm))
        .child(pill(tall * 0.78, tall * 0.2, arm, tall * 0.32))
        .child(pill(tall * 0.5, tall * 0.42, tall * 0.4, arm))
}

/// Nothing left to do: a desert that keeps the hour and the season.
pub fn desert(app: &App, at: i64, w: f32, h: f32) -> El {
    let leans = crate::lively::leans;
    let time = LocalTime::at(at * 1000);
    let (hour, month) = (i64::from(time.hour), i64::from(time.month));
    let (top, low, light, stars) = sky(hour);
    let [near, mid, far] = ground(month);
    let night = |c: u32| if stars { Color::srgb(c).mix(Color::srgb(0x0B1233), 0.62) } else { Color::srgb(c) };
    // The sun crosses from six to six, and the moon the other half.
    let across = ((hour * 60 + i64::from(time.minute) + 1440 - if stars { 1200 } else { 300 }) % 1440) as f32 / if stars { 540.0 } else { 900.0 };
    let across = across.clamp(0.04, 0.96);
    let high = (across * std::f32::consts::PI).sin();
    let size = h * 0.17;
    let (sx, sy) = (w * (0.1 + across * 0.72), h * (0.56 - high * 0.42));
    let hill = |x: f32, y: f32, wide: f32, c: Color| el().pin(Some(w * x), Some(h * y), None, None).size(w * wide, w * wide).radius(w * wide / 2.0).fill(c);
    crate::lively::watches(el(), w, h).key("desert").size(w, h).radius(18.0).clip_rounded(18.0).gradient(Color::srgb(top), Color::srgb(low)).a11y_hidden()
        .transition(Transition::scale(0.96).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.6, 0.12), Spring::new(0.2, 0.0))))
        .children((stars).then(|| el().pin(Some(0.0), Some(0.0), None, None).size(w, h).children((0..26).map(|i| {
            let (x, y) = ((i * 73 % 100) as f32 / 100.0, (i * 41 % 60) as f32 / 100.0);
            let s = 1.4 + (i % 3) as f32 * 0.7;
            let star = el().pin(Some(w * x), Some(h * y), None, None).size(s, s).radius(s / 2.0).fill(Color::srgb(0xFFFFFF).alpha(0.85));
            crate::lively::goes(app, star, LoopSpec::opacity(3.0 + f64::from(i % 5), f64::from(i % 7) * 0.4, 0.25, 1.0))
        }))))
        .child(leans(app, el().pin(Some(sx - size), Some(sy - size), None, None), 0).size(size * 3.0, size * 3.0).radius(size * 1.5).fill(Color::srgb(light).alpha(0.16)))
        .child(leans(app, el().key("light").pin(Some(sx), Some(sy), None, None), 0).size(size, size).radius(size / 2.0).fill(Color::srgb(light))
            .transition(Transition::offset(0.0, h * 0.4).springs(SpringPair::new(Spring::new(1.1, 0.1), Spring::new(0.2, 0.0)))))
        .child(leans(app, hill(-0.12, 0.62, 0.75, night(far)), 0))
        .child(leans(app, hill(0.42, 0.56, 0.8, night(far)), 0))
        .child(leans(app, hill(0.12, 0.72, 0.9, night(mid)), 1))
        .child(leans(app, saguaro(w * 0.66, h * 0.86, h * 0.34, night(near)), 2))
        .child(leans(app, saguaro(w * 0.16, h * 0.88, h * 0.22, night(near)), 2))
        .child(leans(app, hill(-0.35, 0.84, 1.3, night(near)), 2))
        .child(leans(app, hill(0.3, 0.86, 1.4, night(near)), 2))
}

impl App {
    /// Shows a message leaving.
    pub fn fly(&mut self) {
        self.sound("Pop");
        self.slept = None;
        self.flights += 1;
        self.flying = Some(None);
    }

    /// Shows a conversation going to sleep, from where it is in the list.
    pub fn nod_off(&mut self, thread: i64) {
        let Some(i) = self.rows.iter().position(|r| r.thread == thread) else { return };
        let r = &self.rows[i];
        let y = (102.0 + i as f32 * crate::ui::row_h(self, false) - self.scrolled.get()).clamp(96.0, 560.0);
        self.slept = Some((r.name.clone(), r.subject.clone(), y));
        self.flights += 1;
        self.flying = Some(None);
    }

    /// Plays one of the Mac's own sounds, quietly, if someone turned them on.
    pub fn sound(&self, name: &str) {
        if !self.prefs.sounds || cfg!(test) || !cfg!(target_os = "macos") {
            return;
        }
        let file = format!("/System/Library/Sounds/{name}.aiff");
        std::thread::spawn(move || std::process::Command::new("/usr/bin/afplay").args(["-v", "0.35", &file]).status());
    }

    /// Lets the envelope go once it has been seen.
    pub fn poll_flight(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(until) = &mut self.flying else { return false };
        let until = *until.get_or_insert(clock + if self.slept.is_some() { 0.16 } else { STAYS });
        if clock >= until {
            self.flying = None;
            tx.animated();
            return true;
        }
        tx.wake_at(until);
        false
    }

    /// Whether every inbox is empty and there's nothing on its way in.
    pub fn is_all_clear(&self) -> bool {
        self.mail.is_empty() && !self.accounts.is_empty() && self.status() != crate::app::Status::Checking
    }
}

/// The desert with a few words under it.
pub fn all_clear(app: &App, t: &Theme, at: i64, w: f32) -> El {
    col().items_center().gap(14.0).child(desert(app, at, w, w * 0.5))
        .child(text("You’re all caught up").key("caught-up").font(font(17.0, 700.0)).color(t.text))
        .child(text("Every inbox is empty.").font(font(13.5, 400.0)).color(t.soft))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hour_and_month_has_a_picture() {
        for h in 0..24 {
            let (top, low, ..) = sky(h);
            assert_ne!(top, low);
        }
        assert!(sky(0).3 && sky(23).3 && !sky(12).3);
        for m in 1..=12 {
            let [a, b, c] = ground(m);
            assert!(a != b && b != c);
        }
    }
}
