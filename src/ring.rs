//! The envelope in the menu bar, and how it moves: it rocks when mail comes, flies off when one is sent, and
//! breathes while it looks for more. Drawn from one picture, a frame at a time, only while it moves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use rune::{Tray, TrayIcon};

const WIDE: usize = 44;
const TALL: usize = 36;
/// Frames a second. It's small, so more wouldn't show.
const RATE: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    /// Mail came.
    Came,
    /// A message went.
    Went,
    /// Looking for mail.
    Looks,
}

impl Ring {
    fn lasts(self) -> f32 {
        match self {
            Self::Came => 1.7,
            Self::Went => 1.0,
            Self::Looks => 1.6,
        }
    }
}

/// How dark each dot is, for the open envelope and the solid one.
static SHAPES: LazyLock<[Vec<f32>; 2]> = LazyLock::new(|| {
    let open: Vec<f32> = include_bytes!("../assets/menubar.rgba").chunks_exact(4).map(|p| f32::from(p[3]) / 255.0).collect();
    // Solid all over but for the flap, which shows as a gap.
    let solid = (0..WIDE * TALL).map(|i| {
        let (x, y) = ((i % WIDE) as f32 + 0.5, (i / WIDE) as f32 + 0.5);
        let (dx, dy) = (((x - 22.0).abs() - 11.0).max(0.0), ((y - 18.0).abs() - 7.0).max(0.0));
        let body = (6.3 - dx.hypot(dy)).clamp(0.0, 1.0).min(1.0);
        let inside = (x - 22.0).abs() < 12.6 && (y - 18.0).abs() < 8.6;
        if inside { body * (1.0 - open[i]) } else { body }
    }).collect();
    [open, solid]
});

/// The envelope turned, moved and sized, as how dark each dot is.
fn posed(shape: &[f32], turn: f32, (mx, my): (f32, f32), size: f32) -> Vec<f32> {
    let (sin, cos) = turn.sin_cos();
    let at = |x: i32, y: i32| if (0..WIDE as i32).contains(&x) && (0..TALL as i32).contains(&y) { shape[y as usize * WIDE + x as usize] } else { 0.0 };
    (0..WIDE * TALL).map(|i| {
        if size < 0.02 {
            return 0.0;
        }
        let (x, y) = ((i % WIDE) as f32 + 0.5 - 22.0 - mx, (i / WIDE) as f32 + 0.5 - 18.0 - my);
        let (u, v) = ((x * cos + y * sin) / size + 21.5, (y * cos - x * sin) / size + 17.5);
        let (a, b) = (u.floor(), v.floor());
        let (p, q) = (u - a, v - b);
        let (a, b) = (a as i32, b as i32);
        (at(a, b) * (1.0 - p) + at(a + 1, b) * p) * (1.0 - q) + (at(a, b + 1) * (1.0 - p) + at(a + 1, b + 1) * p) * q
    }).collect()
}

/// What it looks like some seconds in. `solid` is for when something's waiting.
fn frame(ring: Ring, t: f32, solid: bool) -> Vec<f32> {
    let shape = &SHAPES[usize::from(solid)];
    match ring {
        Ring::Came => {
            let fades = (-2.4 * t).exp();
            posed(shape, 0.34 * fades * (t * 17.0).sin(), (0.0, -4.0 * (-4.0 * t).exp() * (t * 8.5).sin().abs()), 1.0)
        }
        Ring::Went if t < 0.5 => {
            let k = (t / 0.5).powi(2);
            posed(shape, -0.35 * k, (30.0 * k, -26.0 * k), 1.0 - 0.45 * k)
        }
        Ring::Went => {
            let k = 1.0 - (1.0 - (t - 0.5) / 0.5).clamp(0.0, 1.0).powi(3);
            posed(shape, 0.0, (0.0, 30.0 * (1.0 - k)), 1.0)
        }
        Ring::Looks => posed(shape, 0.0, (0.0, 0.0), 1.0 - 0.13 * (t * std::f32::consts::PI / 0.8).sin().powi(2)),
    }
}

fn picture(dark: &[f32]) -> TrayIcon {
    let dots = dark.iter().flat_map(|a| [0, 0, 0, (a * 255.0).round() as u8]).collect();
    TrayIcon::rgba(WIDE as u32, TALL as u32, dots).template(true)
}

/// The envelope at rest.
pub fn still(solid: bool) -> TrayIcon {
    picture(&SHAPES[usize::from(solid)])
}

pub fn put(tray: &Mutex<Tray>, icon: TrayIcon) {
    if let Ok(t) = tray.lock() {
        t.set_icon(icon).ok();
    }
}

/// Moves it once, and leaves it at rest. Nothing happens while it's still moving from the last time.
pub fn play(tray: &Arc<Mutex<Tray>>, ring: Ring, solid: Arc<AtomicBool>, busy: &Arc<AtomicBool>) {
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let (tray, busy) = (Arc::downgrade(tray), busy.clone());
    std::thread::spawn(move || {
        for i in 0..(ring.lasts() * RATE) as usize {
            let Some(tray) = tray.upgrade() else { break };
            put(&tray, picture(&frame(ring, i as f32 / RATE, solid.load(Ordering::Acquire))));
            drop(tray);
            std::thread::sleep(Duration::from_secs_f32(1.0 / RATE));
        }
        busy.store(false, Ordering::Release);
        if let Some(tray) = tray.upgrade() {
            put(&tray, still(solid.load(Ordering::Acquire)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_ends_where_it_rests() {
        for solid in [false, true] {
            let rest = &SHAPES[usize::from(solid)];
            assert!(rest.iter().sum::<f32>() > 100.0);
            for ring in [Ring::Came, Ring::Went, Ring::Looks] {
                let end = frame(ring, ring.lasts(), solid);
                let off = end.iter().zip(rest).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(off < 0.2, "{ring:?} ends {off} from where it rests");
                let middle = frame(ring, ring.lasts() * 0.24, solid);
                assert!(middle.iter().zip(rest).any(|(a, b)| (a - b).abs() > 0.4), "{ring:?} moves");
            }
        }
        // The solid one is darker.
        assert!(SHAPES[1].iter().sum::<f32>() > SHAPES[0].iter().sum::<f32>() * 1.2);
    }

    /// Writes its frames side by side, to look at.
    #[test]
    #[ignore]
    fn film_it() {
        for (name, ring) in [("came", Ring::Came), ("went", Ring::Went), ("looks", Ring::Looks)] {
            let n = (ring.lasts() * RATE) as usize;
            let all: Vec<u8> = (0..n).flat_map(|i| frame(ring, i as f32 / RATE, true)).map(|a| (a * 255.0) as u8).collect();
            std::fs::write(format!("/tmp/ring-{name}.gray"), all).unwrap();
        }
    }
}
