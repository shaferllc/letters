//! Marking up a picture before it goes: an arrow, a box, something hidden, or only a part of it.
//! Marks are put into the picture itself, so what's hidden can't be uncovered by whoever gets it.

use std::path::{Path, PathBuf};

use rune::{Color, Drag, El, Phase, Pixels, Shape, Tx, col, el, row, text};
use rune_kit::Kit;

use crate::app::App;
use crate::pages::button;
use crate::theme::{Theme, font};
use crate::ui::BAR_H;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Arrow,
    Box,
    Hide,
    Crop,
}

const TOOLS: [(Tool, &str, &str); 4] = [(Tool::Arrow, "Arrow", "ink-arrow"), (Tool::Box, "Box", "ink-box"), (Tool::Hide, "Hide", "ink-hide"), (Tool::Crop, "Crop", "ink-crop")];
const COLORS: [(u32, &str); 4] = [(0xEF4444, "Red"), (0x2563EB, "Blue"), (0x16A34A, "Green"), (0x111827, "Black")];
/// How many steps can be undone.
const STEPS: usize = 12;

#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    /// Four bytes each, rows from the top.
    pub rgba: Vec<u8>,
}

impl Picture {
    /// Reads a picture file. Anything but a PNG goes through the Mac's own converter.
    pub fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let png = if bytes.starts_with(b"\x89PNG") { bytes } else { converted(path)? };
        let (w, h, rgba) = rune::image::png_rgba_bytes(&png)?;
        let (w, h) = (w as usize, h as usize);
        (rgba.len() == w * h * 4 && w > 0 && h > 0).then_some(Self { w, h, rgba })
    }

    pub fn pixels(&self) -> Pixels {
        Pixels::from_rgba(self.w as u32, self.h as u32, self.rgba.clone())
    }

    fn put(&mut self, x: i64, y: i64, c: [u8; 3], share: f32) {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        for (k, c) in c.iter().enumerate() {
            let was = f32::from(self.rgba[i + k]);
            self.rgba[i + k] = (was + (f32::from(*c) - was) * share).round() as u8;
        }
        self.rgba[i + 3] = self.rgba[i + 3].max((share * 255.0) as u8);
    }

    /// A line with round ends and soft edges.
    fn line(&mut self, a: (f32, f32), b: (f32, f32), wide: f32, c: [u8; 3]) {
        let r = wide / 2.0;
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let long = (dx * dx + dy * dy).max(1e-6);
        let span = |p: f32, q: f32, most: usize| ((p.min(q) - r - 1.0).floor().max(0.0) as i64)..=((p.max(q) + r + 1.0).ceil().min(most as f32) as i64);
        for y in span(a.1, b.1, self.h) {
            for x in span(a.0, b.0, self.w) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = (((px - a.0) * dx + (py - a.1) * dy) / long).clamp(0.0, 1.0);
                let far = (px - a.0 - t * dx).hypot(py - a.1 - t * dy);
                let share = (r + 0.5 - far).clamp(0.0, 1.0);
                if share > 0.0 {
                    self.put(x, y, c, share);
                }
            }
        }
    }

    /// How thick a mark is, for a picture this size.
    fn pen(&self) -> f32 {
        (self.w.max(self.h) as f32 / 260.0).clamp(3.0, 14.0)
    }

    pub fn arrow(&mut self, a: (f32, f32), b: (f32, f32), c: [u8; 3]) {
        let pen = self.pen();
        self.line(a, b, pen, c);
        let turn = (b.1 - a.1).atan2(b.0 - a.0);
        let head = (pen * 5.0).min((b.0 - a.0).hypot(b.1 - a.1) * 0.6);
        for side in [2.6, -2.6] {
            self.line(b, (b.0 + head * (turn + side).cos(), b.1 + head * (turn + side).sin()), pen, c);
        }
    }

    /// A rectangle's corners inside the picture: left, top, right, bottom.
    fn inside(&self, a: (f32, f32), b: (f32, f32)) -> (usize, usize, usize, usize) {
        let at = |v: f32, most: usize| v.round().clamp(0.0, most as f32) as usize;
        (at(a.0.min(b.0), self.w), at(a.1.min(b.1), self.h), at(a.0.max(b.0), self.w), at(a.1.max(b.1), self.h))
    }

    pub fn frame(&mut self, a: (f32, f32), b: (f32, f32), c: [u8; 3]) {
        let pen = self.pen();
        let (l, t, r, z) = self.inside(a, b);
        let p = |x: usize, y: usize| (x as f32, y as f32);
        for (a, b) in [(p(l, t), p(r, t)), (p(r, t), p(r, z)), (p(r, z), p(l, z)), (p(l, z), p(l, t))] {
            self.line(a, b, pen, c);
        }
    }

    /// Fills a part with its average color. Blurs and mosaics can be read back, and this can't.
    pub fn hide(&mut self, a: (f32, f32), b: (f32, f32)) {
        let (l, t, r, z) = self.inside(a, b);
        if r <= l || z <= t {
            return;
        }
        let mut sum = [0_u64; 3];
        for y in t..z {
            for x in l..r {
                let i = (y * self.w + x) * 4;
                (0..3).for_each(|k| sum[k] += u64::from(self.rgba[i + k]));
            }
        }
        let n = ((r - l) * (z - t)) as u64;
        let c = sum.map(|s| (s / n) as u8);
        for y in t..z {
            for x in l..r {
                let i = (y * self.w + x) * 4;
                self.rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }

    /// Paints a part one color.
    pub fn cover(&mut self, a: (f32, f32), b: (f32, f32), c: [u8; 3]) {
        // Outward to whole pixels, so no edge is left showing.
        let (l, t, r, z) = self.inside((a.0.floor(), a.1.floor()), (b.0.ceil(), b.1.ceil()));
        for y in t..z {
            for x in l..r {
                let i = (y * self.w + x) * 4;
                self.rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }

    /// Half as wide and half as tall.
    pub fn half(&self) -> Self {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                for k in 0..4 {
                    let at = |dx: usize, dy: usize| u16::from(self.rgba[((y * 2 + dy) * self.w + x * 2 + dx) * 4 + k]);
                    rgba.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8);
                }
            }
        }
        Self { w, h, rgba }
    }

    pub fn crop(&mut self, a: (f32, f32), b: (f32, f32)) {
        let (l, t, r, z) = self.inside(a, b);
        if r < l + 8 || z < t + 8 {
            return;
        }
        let rgba = (t..z).flat_map(|y| self.rgba[(y * self.w + l) * 4..(y * self.w + r) * 4].iter().copied()).collect();
        *self = Self { w: r - l, h: z - t, rgba };
    }

    /// A PNG of it. Each row says how it differs from the pixel before, which packs screenshots well.
    pub fn png(&self) -> Vec<u8> {
        fn part(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend((data.len() as u32).to_be_bytes());
            let from = out.len();
            out.extend(kind);
            out.extend(data);
            let mut crc = u32::MAX;
            for b in &out[from..] {
                crc ^= u32::from(*b);
                for _ in 0..8 {
                    crc = if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            out.extend((!crc).to_be_bytes());
        }
        let mut rows = Vec::with_capacity(self.rgba.len() + self.h);
        for row in self.rgba.chunks_exact(self.w * 4) {
            rows.push(1);
            rows.extend(row.iter().enumerate().map(|(i, b)| b.wrapping_sub(if i < 4 { 0 } else { row[i - 4] })));
        }
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut head = Vec::new();
        head.extend((self.w as u32).to_be_bytes());
        head.extend((self.h as u32).to_be_bytes());
        head.extend([8, 6, 0, 0, 0]);
        part(&mut out, b"IHDR", &head);
        part(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 4));
        part(&mut out, b"IEND", &[]);
        out
    }
}

/// The outline of a straight line this thick.
fn bar_between(a: (f32, f32), b: (f32, f32), wide: f32) -> String {
    let long = (b.0 - a.0).hypot(b.1 - a.1).max(0.01);
    let (x, y) = (-(b.1 - a.1) / long * wide / 2.0, (b.0 - a.0) / long * wide / 2.0);
    format!("M{} {}L{} {}L{} {}L{} {}Z", a.0 + x, a.1 + y, b.0 + x, b.1 + y, b.0 - x, b.1 - y, a.0 - x, a.1 - y)
}

/// A JPEG, HEIC or GIF as a PNG.
fn converted(path: &Path) -> Option<Vec<u8>> {
    let to = std::env::temp_dir().join(format!("letters-ink-{}-{}.png", std::process::id(), crate::app::now()));
    let done = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "png"]).arg(path).arg("--out").arg(&to).output().ok()?;
    let bytes = done.status.success().then(|| std::fs::read(&to).ok()).flatten();
    std::fs::remove_file(&to).ok();
    bytes
}

pub fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "heic", "gif"].iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// The picture being marked up.
pub struct Ink {
    pub file: PathBuf,
    pub now: Picture,
    pub pixels: Pixels,
    before: Vec<Picture>,
    pub tool: Tool,
    pub color: u32,
    /// The mark being drawn, in the picture's own points.
    pub drag: Option<((f32, f32), (f32, f32))>,
}

impl Ink {
    pub fn new(file: PathBuf, now: Picture) -> Self {
        Self { file, pixels: now.pixels(), now, before: Vec::new(), tool: Tool::Arrow, color: COLORS[0].0, drag: None }
    }

    /// Puts the mark being drawn in the picture.
    pub fn finish(&mut self) {
        let Some((a, b)) = self.drag.take() else { return };
        // A press that didn't go anywhere isn't a mark.
        if (a.0 - b.0).abs().max((a.1 - b.1).abs()) < 6.0 {
            return;
        }
        self.before.push(self.now.clone());
        if self.before.len() > STEPS {
            self.before.remove(0);
        }
        let c = [(self.color >> 16) as u8, (self.color >> 8) as u8, self.color as u8];
        match self.tool {
            Tool::Arrow => self.now.arrow(a, b, c),
            Tool::Box => self.now.frame(a, b, c),
            Tool::Hide => self.now.hide(a, b),
            Tool::Crop => self.now.crop(a, b),
        }
        self.pixels = self.now.pixels();
    }

    pub fn undo(&mut self) {
        if let Some(p) = self.before.pop() {
            self.now = p;
            self.pixels = self.now.pixels();
        }
    }
}

impl App {
    /// Whether a picture has the whole window.
    pub fn is_inking(&self) -> bool {
        self.ink.is_some() && self.writing.is_some()
    }

    pub fn open_ink(&mut self, i: usize) {
        let Some(file) = self.writing.as_ref().and_then(|w| w.files.get(i)).cloned() else { return };
        match Picture::read(&file) {
            Some(p) => self.ink = Some(Ink::new(file, p)),
            None => self.say("That picture can’t be opened here"),
        }
    }

    /// Puts the marked picture in place of the one that was attached.
    pub fn keep_ink(&mut self) {
        let Some(ink) = self.ink.take() else { return };
        if ink.before.is_empty() {
            return;
        }
        let Some(w) = &mut self.writing else { return };
        let Some(i) = w.files.iter().position(|f| *f == ink.file) else { return };
        let to = ink.file.with_extension("png");
        if std::fs::write(&to, ink.now.png()).is_err() {
            return self.say("The picture couldn’t be saved, so the one before was kept");
        }
        if to != ink.file {
            std::fs::remove_file(&ink.file).ok();
            // Where it is in the text goes by its name.
            let (was, is) = (crate::files::shown(&ink.file), crate::files::shown(&to));
            w.body = rune::TextEdit::new(w.body.text.replace(&format!("![{was}]"), &format!("![{is}]")));
        }
        w.files[i] = to.clone();
        self.shots.remove(&ink.file);
        self.shots.insert(to, (ink.pixels, ink.now.w as f32, ink.now.h as f32));
        self.save_writing();
    }

    /// Reads the pictures that go with the draft, to show them.
    pub fn read_shots(&mut self) {
        let files: Vec<PathBuf> = self.writing.iter().flat_map(|w| w.files.iter().filter(|f| is_picture(f)).cloned()).collect();
        self.shots.retain(|f, _| files.contains(f));
        for f in files {
            if !self.shots.contains_key(&f) && let Some(p) = Picture::read(&f) {
                self.shots.insert(f, (p.pixels(), p.w as f32, p.h as f32));
            }
        }
    }

    /// Puts an attached picture where the caret is, or takes it out of the text.
    pub fn picture_in_text(&mut self, i: usize) {
        let Some(w) = &mut self.writing else { return };
        let Some(name) = w.files.get(i).map(|f| crate::files::shown(f)) else { return };
        let mark = format!("![{name}]");
        if w.body.text.contains(&mark) {
            let left = w.body.text.replace(&format!("\n{mark}\n"), "\n").replace(&mark, "");
            w.body = rune::TextEdit::new(left);
        } else {
            let at = w.body.focus.min(w.body.text.len());
            let before = &w.body.text[..at];
            let gap = if before.is_empty() || before.ends_with("\n\n") { "" } else if before.ends_with('\n') { "\n" } else { "\n\n" };
            w.body.set_selection(at, at);
            w.body.insert(&format!("{gap}{mark}\n\n"));
        }
        self.save_writing();
    }

    /// Files dropped on a message. Pictures go in the text, and the rest are attached.
    pub fn drop_in(&mut self, files: &[PathBuf]) {
        let had = self.writing.as_ref().map_or(0, |w| w.files.len());
        self.attach_files(files);
        if !self.prefs.rich {
            return;
        }
        let new: Vec<usize> = self.writing.iter().flat_map(|w| w.files.iter().enumerate().skip(had).filter(|(_, f)| is_picture(f)).map(|(i, _)| i)).collect();
        new.into_iter().for_each(|i| self.picture_in_text(i));
    }
}

pub fn page(app: &App, t: &Theme, _: &Kit) -> Option<El> {
    let ink = app.ink.as_ref()?;
    let bar = row().w_full().h(BAR_H).pl(92.0).pr(18.0).gap(6.0).items_center().window_drag()
        .children(TOOLS.iter().map(|(tool, name, key)| {
            let on = ink.tool == *tool;
            el().key(*key).role("radio").label(*name).checked(on).focusable(true).h(30.0).px(12.0).center().radius(7.0).fill(if on { t.accent } else { t.field }).press(t.press)
                .child(text(*name).font(font(13.0, 600.0)).color(if on { t.on_accent } else { t.text }))
                .on_press(|s: &mut App, _: &mut Tx| if let Some(i) = &mut s.ink { i.tool = *tool })
        }))
        .child(el().w(6.0))
        .children(COLORS.iter().map(|(c, name)| {
            let on = ink.color == *c;
            el().key(format!("ink-{name}")).role("radio").label(*name).checked(on).focusable(true).size(26.0, 26.0).center().radius(13.0).fill(if on { t.field } else { Color::TRANSPARENT })
                .child(el().size(16.0, 16.0).radius(8.0).fill(Color::srgb(*c)).border(1.0, t.edge))
                .on_press(|s: &mut App, _: &mut Tx| if let Some(i) = &mut s.ink { i.color = *c })
        }))
        .child(el().grow(1.0))
        .child(button(t, "ink-undo", "Undo", false).on_press(|s: &mut App| if let Some(i) = &mut s.ink { i.undo() }))
        .child(button(t, "ink-cancel", "Cancel", false).on_press(|s: &mut App| s.ink = None))
        .child(button(t, "ink-done", "Done", true).on_press(|s: &mut App| s.keep_ink()));
    let (w, h) = (ink.now.w as f32, ink.now.h as f32);
    let (wide, tall) = app.space.get();
    // As large as there's room for, and no larger than it is.
    let k = ((wide - 60.0).min(1100.0) / w).min((tall - 150.0) / h).min(1.0).max(0.02);
    let mut picture = el().key("ink").role("img").label("The picture. Drag on it to mark it").size(w * k, h * k).test_id(crate::shy::PICTURE).pixels(&ink.pixels).cursor(rune::Cursor::Crosshair)
        .on_drag(|s: &mut App, d: &mut Drag, _: &mut Tx| {
            let Some(i) = &mut s.ink else { return };
            let k = i.now.w as f32 / d.w.max(1.0);
            let (a, b) = ((d.start_x * k, d.start_y * k), (d.x * k, d.y * k));
            i.drag = Some((a, b));
            if d.phase == Phase::Up {
                i.finish();
            }
        });
    if let Some((a, b)) = ink.drag {
        let (a, b) = ((a.0 * k, a.1 * k), (b.0 * k, b.1 * k));
        let c = Color::srgb(ink.color);
        let pen = (ink.now.pen() * k).max(1.5);
        picture = picture.child(match ink.tool {
            Tool::Arrow => el().size(w * k, h * k).pin(Some(0.0), Some(0.0), None, None).shape(Shape::new().fill_svg(&bar_between(a, b, pen), c)),
            tool => {
                let r = el().size((a.0 - b.0).abs(), (a.1 - b.1).abs()).pin(Some(a.0.min(b.0)), Some(a.1.min(b.1)), None, None);
                match tool {
                    Tool::Box => r.border(pen, c),
                    Tool::Hide => r.fill(Color::srgb(0x808080)),
                    _ => r.border(1.5, t.accent).fill(t.accent.alpha(0.15)),
                }
            }
        });
    }
    let about = match ink.tool {
        Tool::Arrow => "Drag toward what you want them to see.",
        Tool::Box => "Drag across what matters.",
        Tool::Hide => "Drag across what they shouldn’t see. It’s painted over for good, so no one can uncover it.",
        Tool::Crop => "Drag across the part to keep.",
    };
    Some(col().key("ink-page").w_full().h_full().fill(t.bg).child(bar).child(el().w_full().h(1.0).fill(t.edge))
        .child(col().w_full().grow(1.0).min_h(0.0).items_center().justify_center().gap(12.0).child(picture).child(text(about).font(font(12.5, 400.0)).color(t.soft))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: usize, h: usize) -> Picture {
        Picture { w, h, rgba: (0..w * h).flat_map(|i| [(i % 251) as u8, 200, 90, 255]).collect() }
    }

    #[test]
    fn a_picture_survives_being_saved_and_marks_land_where_they_should() {
        let mut p = plain(120, 80);
        assert!(rune::image::png_rgba_bytes(&p.png()) == Some((120, 80, p.rgba.clone())), "the PNG reads back the same");
        let at = |p: &Picture, x: usize, y: usize| p.rgba[(y * p.w + x) * 4..][..3].to_vec();
        p.arrow((10.0, 40.0), (100.0, 40.0), [255, 0, 0]);
        assert_eq!(at(&p, 50, 40), [255, 0, 0]);
        assert_ne!(at(&p, 50, 70), [255, 0, 0]);
        p.hide((5.0, 5.0), (60.0, 20.0));
        assert!((5..60).all(|x| at(&p, x, 10) == at(&p, 5, 5)), "one color, with nothing left of what was there");
        p.crop((20.0, 10.0), (70.0, 50.0));
        assert_eq!((p.w, p.h, p.rgba.len()), (50, 40, 50 * 40 * 4));
        // Drawn past the edge, it stops at it.
        p.frame((-30.0, -30.0), (500.0, 500.0), [0, 0, 255]);
        p.arrow((-10.0, -10.0), (900.0, 900.0), [0, 0, 255]);
    }
}
