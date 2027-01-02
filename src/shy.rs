//! A picture of Letters without what's in it, to go with a request. Words are covered unless they're known
//! to be Letters' own, so something new or missed is covered too. Pictures are covered whole.

use std::collections::HashSet;
use std::sync::OnceLock;

use rune::{ElementInfo, FramePixels};

use crate::ink::Picture;

/// Marks an element to cover whatever it says: pictures, which have no words to go by, and fields whose
/// hint may be about someone.
pub const PICTURE: &str = "picture";

/// Letters' own words that aren't a command or in bold in its help.
const WORDS: &str = include_str!("words.txt");

/// A label without the marks around it.
fn plain(s: &str) -> String {
    s.trim().trim_end_matches(['…', ':', '.', ',', ' ']).to_lowercase()
}

fn ours() -> &'static (HashSet<String>, String) {
    static OURS: OnceLock<(HashSet<String>, String)> = OnceLock::new();
    OURS.get_or_init(|| {
        let mut out: HashSet<String> = WORDS.lines().map(plain).collect();
        out.extend(crate::bar::COMMANDS.iter().map(|(n, _)| plain(n)));
        for b in crate::help::file().split("**").skip(1).step_by(2) {
            out.insert(plain(b));
            out.extend(b.split(", ").map(plain));
        }
        out.remove("");
        (out, crate::help::file().replace("**", "").to_lowercase())
    })
}

/// Whether these words are Letters' own: a label it has, or a sentence out of its help.
pub fn is_ours(s: &str) -> bool {
    let (labels, help) = ours();
    let p = plain(s);
    // A letter alone is someone's initial, though it's a key in the help too.
    if p.chars().count() == 1 && p.chars().all(char::is_alphanumeric) {
        return false;
    }
    p.is_empty() || labels.contains(&p) || (p.split_whitespace().count() > 5 && help.contains(&p))
}

/// The parts to cover: left, top, right and bottom, in the window's points.
pub fn parts(all: &[ElementInfo]) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    // The request's own card is put away before the picture is taken.
    for e in all.iter().filter(|e| !e.path.contains("wish")) {
        let picture = e.test_id.as_deref() == Some(PICTURE);
        let words = match &e.text {
            Some(t) => !is_ours(t),
            // Something with a typeface and no words given is a field that keeps them to itself.
            None => e.text_style.is_some(),
        };
        if !picture && !words {
            continue;
        }
        let [x, y, w, h] = e.rect;
        let (l, t, mut r, mut b) = (x, y, x + w, y + h);
        // Words can run past the box they're in.
        if let Some([tw, th]) = e.text_size {
            r = r.max(x + e.inset[0] + tw);
            b = b.max(y + e.inset[1] + th);
        }
        if r > l && b > t {
            out.push([l - 1.0, t - 1.0, r + 1.0, b + 1.0]);
        }
    }
    out
}

/// What was on the screen, with those parts covered and no larger than a request needs.
pub fn covered(shot: &FramePixels, parts: &[[f32; 4]]) -> Option<Picture> {
    let (w, h) = (shot.width as usize, shot.height as usize);
    if w == 0 || h == 0 || shot.rgba.len() != w * h * 4 {
        return None;
    }
    let mut p = Picture { w, h, rgba: shot.rgba.to_vec() };
    // Light or dark, going by a few hundred spots.
    let step = (w * h / 400).max(1);
    let spots = shot.rgba.chunks_exact(4).step_by(step).map(|c| u32::from(c[1]));
    let dark = spots.clone().sum::<u32>() / (spots.count().max(1) as u32) < 110;
    let c = if dark { [0x4B, 0x51, 0x5C] } else { [0xC5, 0xCA, 0xD3] };
    for [l, t, r, b] in parts {
        p.cover((l * shot.scale, t * shot.scale), (r * shot.scale, b * shot.scale), c);
    }
    Some(if shot.scale >= 2.0 { p.half() } else { p })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_letters_own_words_are_left() {
        for ours in ["Archive", "Today", "New Message", "Continue on GitHub", "Settings", "Snoozed", ""] {
            assert!(is_ours(ours), "{ours}");
        }
        for theirs in ["Priya Raman", "priya@northfork.test", "Invoice 1147", "$1,274.40", "GitHub", "Proton", "11:34 AM", "483920", "example.test", "PR", "W", "7", "Hi Alex", "Archive the Whitlock mail"] {
            assert!(!is_ours(theirs), "{theirs}");
        }
    }

    #[test]
    fn every_picture_and_changing_hint_is_marked() {
        for (name, code) in [("ui", include_str!("ui.rs")), ("pages", include_str!("pages.rs")), ("ink", include_str!("ink.rs")), ("welcome", include_str!("welcome.rs")), ("settings", include_str!("settings.rs")), ("places", include_str!("places.rs"))] {
            for (i, _) in code.match_indices(".pixels(").chain(code.match_indices(".placeholder(hint")).chain(code.match_indices(".placeholder(format!(\"New category")) {
                // `ink.now.pixels()` makes one, and doesn't draw it.
                if code[i..].starts_with(".pixels()") {
                    continue;
                }
                let near = &code[code.floor_char_boundary(i.saturating_sub(200))..i];
                assert!(near.contains("shy::PICTURE"), "{name}.rs draws something at {i} that a request's picture would show");
            }
        }
    }

    #[test]
    fn what_is_covered_cannot_be_read_back() {
        let shot = FramePixels { width: 8, height: 8, scale: 1.0, rgba: (0..256).map(|i| if i % 4 == 3 { 255 } else { 200 + (i / 8) as u8 }).collect() };
        let p = covered(&shot, &[[2.0, 2.0, 5.0, 4.0]]).unwrap();
        let at = |x: usize, y: usize| &p.rgba[(y * 8 + x) * 4..(y * 8 + x) * 4 + 3];
        assert_eq!((at(2, 2), at(4, 3)), (&[0xC5, 0xCA, 0xD3][..], &[0xC5, 0xCA, 0xD3][..]));
        assert_ne!(at(5, 4), &[0xC5, 0xCA, 0xD3][..]);
        assert!(covered(&FramePixels { width: 2, ..shot }, &[]).is_none());
    }
}
