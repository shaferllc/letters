//! Pictures that are alive: what's in them turns and floats, leans toward the mouse, and answers a press. They
//! come to rest by themselves after a while, so a window left open costs nothing.

use std::f32::consts::TAU;

use rune::{Beat, Color, Easing, El, Icon, Live, LoopSpec, Sequence, Spring, Transition, Tx, el, icon, row, text};

use crate::app::App;
use crate::theme::{Theme, font, hue, icons};

/// How long it all moves before it comes to rest, in seconds. Each thing goes round a whole number of times in it.
const AWAKE: f64 = 48.0;
/// As smooth as it needs to be for something this slow.
const PACE: f32 = 30.0;

const WIDE: f32 = 240.0;
const TALL: f32 = 176.0;

/// What a press says, one after another.
const TIPS: [&str; 10] = [
    "J and K go through your mail",
    "⌘K finds anything, and does anything",
    "Hold the mouse down on a message for the wheel",
    "Swipe a message with two fingers to put it away",
    "P clears your inbox a sender at a time",
    "Point at someone’s picture to tick it",
    "Copy a code or mark a bill paid right in the list",
    "S puts a message off until later",
    "Z takes back the last thing you did",
    "T shows what needs you today",
];

#[derive(Debug)]
pub struct Lively {
    /// Where the mouse is over a picture, for what's near, what's in the middle and what's far.
    gaze: [Live<[f32; 2]>; 3],
    /// How often a picture was pressed.
    pub pokes: usize,
    /// When it last woke, by the clock that's since 1970, and how often it has.
    pub woke: i64,
    stirs: usize,
    /// Whether it has come to rest. Nothing goes round then.
    pub resting: bool,
}

impl Default for Lively {
    fn default() -> Self {
        Self { gaze: std::array::from_fn(|_| Live::new([0.0, 0.0])), pokes: 0, woke: crate::app::now(), stirs: 0, resting: false }
    }
}

impl App {
    /// Leans pictures toward a point, each way from -1 to 1. Nothing's built again for it.
    fn look_toward(&self, x: f32, y: f32) {
        let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
        for (g, far) in self.lively.gaze.iter().zip([5.0, 10.0, 17.0]) {
            g.set([x * far, y * far]);
        }
    }

    /// Sets a picture that came to rest going again.
    fn stir(&mut self, tx: &mut Tx) -> bool {
        let rested = self.lively.resting;
        if rested {
            self.lively.resting = false;
            self.lively.woke = crate::app::now();
            self.lively.stirs += 1;
            tx.wake_at_unix((self.lively.woke + AWAKE as i64) * 1000);
        }
        rested
    }

    /// Brings pictures to rest when it's time. True when they just did.
    pub fn come_to_rest(&mut self, now: i64, tx: &mut Tx) -> bool {
        if self.lively.resting {
            return false;
        }
        let until = self.lively.woke + AWAKE as i64;
        self.lively.resting = now >= until;
        if !self.lively.resting {
            tx.wake_at_unix(until * 1000);
        }
        self.lively.resting
    }

    pub fn poke(&mut self, tx: &mut Tx) {
        self.lively.pokes += 1;
        if !self.stir(tx) {
            self.lively.woke = crate::app::now();
        }
        self.sound("Pop");
    }
}

/// Moves something with the mouse: 0 the least, 2 the most.
pub fn leans(app: &App, e: El, how: usize) -> El {
    e.live_offset(app.lively.gaze[how].smooth_with(Spring::new(0.5, 0.25)))
}

/// Has the mouse moving over something lean what's in it. `w` and `h` are its size.
pub fn watches(e: El, w: f32, h: f32) -> El {
    e.on_pointer_move_local(move |s: &mut App, p, tx: &mut Tx| {
        s.look_toward(p.x / w * 2.0 - 1.0, p.y / h * 2.0 - 1.0);
        if !s.stir(tx) {
            tx.live_only();
        }
    })
    .on_hover_change(|s: &mut App, over, _| if !over { s.look_toward(0.0, 0.0) })
}

const fn fly(x: f32, y: f32, turn: f32) -> [Beat; 4] {
    [
        Beat::new(0.0).scale(0.2).opacity(1.0).easing(Easing::EASE_OUT),
        Beat::new(0.45).scale(1.0).translate(x, y).rotate(turn).easing(Easing::EASE_IN),
        Beat::new(0.8).scale(0.9).translate(x * 1.08, y + 12.0).rotate(turn * 1.6).opacity(0.9).easing(Easing::EASE_IN),
        Beat::new(1.15).scale(0.5).translate(x * 1.12, y + 46.0).rotate(turn * 2.2).opacity(0.0),
    ]
}

static BURST: [[Beat; 4]; 16] = [
    fly(-96.0, -34.0, -2.0), fly(-74.0, -66.0, 1.4), fly(-44.0, -82.0, -1.2), fly(-14.0, -92.0, 2.2), fly(18.0, -90.0, -1.8), fly(48.0, -78.0, 1.1), fly(78.0, -60.0, -2.4), fly(98.0, -28.0, 1.7),
    fly(-104.0, 4.0, 1.2), fly(104.0, 8.0, -1.4), fly(-62.0, -38.0, 2.6), fly(64.0, -36.0, -2.1), fly(-30.0, -54.0, 0.9), fly(34.0, -52.0, -0.8), fly(-82.0, 26.0, -1.5), fly(84.0, 30.0, 1.9),
];

static FLOAT: [Beat; 3] = [Beat::new(0.0), Beat::new(2.0).translate(0.0, -6.0).rotate(0.03), Beat::new(4.0)];

/// Bits of color that fly out from the middle of something, once for each press.
fn burst(app: &App, x: f32, y: f32) -> Option<El> {
    let n = app.lively.pokes;
    (n > 0).then(|| {
        el().key(format!("burst-{n}")).pin(Some(x), Some(y), None, None).size(1.0, 1.0).inert().a11y_hidden().children(BURST.iter().enumerate().map(|(i, beats)| {
            let c = hue(i + n);
            let e = match i % 4 {
                0 => el().size(9.0, 9.0).radius(4.5).fill(c),
                1 => el().size(12.0, 6.0).radius(2.0).fill(c),
                2 => el().size(7.0, 11.0).radius(2.0).fill(c),
                _ => el().size(16.0, 16.0).center().child(icon(&icons::SENT, 16.0).color(c)),
            };
            e.pin(Some(-5.0), Some(-5.0), None, None).looping(LoopSpec::sequence(Sequence::new(beats))).loop_times(1)
        }))
    })
}

/// Keeps something moving for as long as pictures are awake.
pub fn goes(app: &App, e: El, how: LoopSpec) -> El {
    if app.lively.resting { e } else { e.looping(how.fps(PACE)) }
}

/// Dots that go round on a ring.
fn ring(app: &App, key: &str, across: f32, turn: f64, how: usize, line: Option<Color>, dots: &[(f32, f32, usize)]) -> El {
    let r = across / 2.0;
    let round = goes(app, el().key(format!("{key}-{}", app.lively.stirs)).size(across, across).radius(r), LoopSpec::rotation(turn))
        .children(line.map(|c| el().pin(Some(0.0), Some(0.0), None, None).size(across, across).radius(r).border(1.0, c)))
        .children(dots.iter().map(|(at, size, c)| {
            let a = at * TAU;
            el().pin(Some(r + a.cos() * r - size / 2.0), Some(r + a.sin() * r - size / 2.0), None, None).size(*size, *size).radius(size / 2.0).fill(hue(*c)).hover_scale(1.7).hover_motion(Spring::new(0.2, 0.5), Spring::new(0.4, 0.2))
        }));
    leans(app, el().pin(Some(WIDE / 2.0 - r), Some(TALL / 2.0 - r), None, None).size(across, across), how).child(round)
}

/// The picture on a screen with nothing on it.
pub fn picture(app: &App, t: &Theme, glyph: &'static Icon) -> El {
    let n = app.lively.pokes;
    let (cx, cy) = (WIDE / 2.0, TALL / 2.0);
    let c = if n == 0 { t.accent } else { t.readable(hue(n - 1)) };
    let halo = leans(app, el().pin(Some(cx - 54.0), Some(cy - 54.0), None, None).size(108.0, 108.0), 0).child(
        goes(app, el().key(format!("halo-{}", app.lively.stirs)).size(108.0, 108.0).radius(54.0).gradient(c.alpha(if t.dark { 0.3 } else { 0.2 }), c.alpha(if t.dark { 0.1 } else { 0.05 })), LoopSpec::scale(4.0, 0.0, 0.95, 1.07)));
    let tile = el().key("poke").role("button").label("A tip").help("Press me").focusable(true).size(64.0, 64.0).center().radius(19.0).fill(if t.dark { t.panel } else { t.bg }).shadow(6.0, 20.0, t.shadow)
        .hover_scale(1.13).press_scale(0.8).hover_motion(Spring::new(0.26, 0.5), Spring::new(0.35, 0.2))
        .rotate(n as f32 * TAU).rotate_motion(Spring::new(0.7, 0.3))
        .child(icon(glyph, 36.0).color(c))
        .on_press(|s: &mut App, tx: &mut Tx| s.poke(tx));
    let floats = goes(app, el().key(format!("float-{}", app.lively.stirs)).size(64.0, 64.0), LoopSpec::sequence(Sequence::new(&FLOAT))).child(tile);
    let stage = el().key("lively").size(WIDE, TALL)
        .child(halo)
        .child(ring(app, "ring-in", 142.0, 16.0, 1, Some(c.alpha(if t.dark { 0.22 } else { 0.14 })), &[(0.03, 11.0, 0), (0.36, 7.0, 2), (0.69, 9.0, 4)]))
        .child(ring(app, "ring-out", 172.0, 24.0, 2, None, &[(0.14, 8.0, 1), (0.42, 13.0, 5), (0.61, 6.0, 3), (0.88, 9.0, 6)]))
        .child(leans(app, el().pin(Some(cx - 32.0), Some(cy - 32.0), None, None).size(64.0, 64.0), 1).child(floats))
        .children(burst(app, cx, cy))
        .children((n > 0).then(|| {
            let tip = TIPS[(n - 1) % TIPS.len()];
            row().key(format!("tip-{n}")).pin(Some(-60.0), Some(-26.0), None, None).w(WIDE + 120.0).justify_center().inert()
                .transition(Transition::asymmetric(Transition::offset(0.0, 26.0).combined(Transition::scale(0.7)).combined(Transition::opacity()).springs(rune::SpringPair::new(Spring::new(0.4, 0.35), Spring::new(0.1, 0.0))), Transition::opacity().springs(rune::SpringPair::new(Spring::NONE, Spring::NONE))))
                .child(row().h(30.0).px(13.0).items_center().radius(15.0).fill(c).shadow(3.0, 12.0, t.shadow.alpha(0.2)).child(text(tip).role("status").font(font(12.5, 650.0)).color(if t.dark { Color::srgb(0x10131A) } else { Color::WHITE }).truncate()))
        }));
    watches(stage, WIDE, TALL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_stops_where_it_began() {
        for turn in [16.0, 24.0, 4.0] {
            assert_eq!(AWAKE % turn, 0.0);
        }
        for b in &BURST {
            let (first, last) = (b[0], b[3]);
            assert!(first.translate == [0.0; 2] && last.opacity == 0.0);
        }
        assert!(FLOAT[0].translate == FLOAT[2].translate);
    }
}
