//! Colours, type and icons.

use rune::{Color, TextStyle};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub side: Color,
    pub list: Color,
    pub text: Color,
    pub soft: Color,
    pub faint: Color,
    pub edge: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub hover: Color,
    pub press: Color,
    pub field: Color,
    pub panel: Color,
    pub danger: Color,
    /// Something that's working.
    pub good: Color,
    pub shadow: Color,
}

pub fn theme(dark: bool) -> Theme {
    let c = Color::srgb;
    let a = Color::srgba;
    if dark {
        Theme {
            dark,
            bg: c(0x17191D),
            side: c(0x1F2227),
            list: c(0x1A1D21),
            text: c(0xECEEF2),
            soft: c(0x9EA5B1),
            faint: c(0x737B88),
            edge: c(0x2C3037),
            accent: c(0x6EA0FF),
            on_accent: c(0x0A1A38),
            hover: a(0xFFFFFF0F),
            press: a(0xFFFFFF1C),
            field: a(0xFFFFFF12),
            panel: c(0x2A2E35),
            danger: c(0xFF7D73),
            good: c(0x4CC38A),
            shadow: a(0x00000080),
        }
    } else {
        Theme {
            dark,
            bg: c(0xFFFFFF),
            side: c(0xEFF1F5),
            list: c(0xF9FAFC),
            text: c(0x171B22),
            soft: c(0x5B6472),
            faint: c(0x7C8593),
            edge: c(0xDCE0E7),
            accent: c(0x2459C9),
            on_accent: c(0xFFFFFF),
            hover: a(0x1020400D),
            press: a(0x1020401A),
            field: a(0x10204010),
            panel: c(0x23282F),
            danger: c(0xC22B21),
            good: c(0x1F8A5B),
            shadow: a(0x10204033),
        }
    }
}

/// The looks there are. The first keeps the word older versions wrote nothing for.
pub const LOOKS: [(&str, &str); 5] = [("", "Standard"), ("paper", "Paper"), ("midnight", "Midnight"), ("desert", "Desert"), ("contrast", "High Contrast")];

/// Accent colours: the word, the name, and the colour in light and in dark.
pub const ACCENTS: [(&str, &str, u32, u32); 8] = [
    ("", "Blue", 0x2459C9, 0x6EA0FF),
    ("violet", "Violet", 0x6B41C9, 0xB49BFF),
    ("pink", "Pink", 0xB02A78, 0xFF8FC7),
    ("red", "Red", 0xBC2F2A, 0xFF8D84),
    ("orange", "Orange", 0xA44A08, 0xFFA45C),
    ("green", "Green", 0x25733F, 0x6FD08F),
    ("teal", "Teal", 0x0F6F78, 0x5CCAD3),
    ("graphite", "Graphite", 0x4A5361, 0xB4BDCB),
];

/// The colours for a look and an accent.
pub fn theme_of(dark: bool, look: &str, accent: &str) -> Theme {
    // Asked for at every frame, and the same until someone changes it.
    type Kept = (bool, String, String, Theme);
    thread_local!(static LAST: std::cell::RefCell<Option<Kept>> = const { std::cell::RefCell::new(None) });
    LAST.with_borrow_mut(|last| match last {
        Some((d, l, a, t)) if *d == dark && l == look && a == accent => *t,
        _ => {
            let t = made(dark, look, accent);
            *last = Some((dark, look.into(), accent.into(), t));
            t
        }
    })
}

fn made(dark: bool, look: &str, accent: &str) -> Theme {
    let c = Color::srgb;
    let mut t = theme(dark);
    let (bg, side, list, field, edge) = match (look, dark) {
        ("paper", false) => (0xFFFDF8, 0xF3EDE1, 0xFAF6EC, 0x4A351010, 0xE4DAC7),
        ("paper", true) => (0x1E1B17, 0x27231D, 0x221F1A, 0xFFF3DF12, 0x3A342B),
        ("midnight", false) => (0xFFFFFF, 0xE7EBF7, 0xF5F7FD, 0x14235012, 0xD3DAEC),
        ("midnight", true) => (0x05070F, 0x0B0F1D, 0x080B16, 0xAFC2FF17, 0x1B2238),
        ("desert", false) => (0xFFFBF7, 0xF6E6D9, 0xFCF3EB, 0x6B2F1012, 0xEBD3C2),
        ("desert", true) => (0x1D1517, 0x2A1E20, 0x23191B, 0xFFE0D014, 0x3F2E2E),
        ("contrast", false) => (0xFFFFFF, 0xFFFFFF, 0xFFFFFF, 0x00000014, 0x6B7280),
        ("contrast", true) => (0x000000, 0x000000, 0x000000, 0xFFFFFF26, 0x9CA3AF),
        _ => (0, 0, 0, 0, 0),
    };
    if edge != 0 {
        (t.bg, t.side, t.list, t.field, t.edge) = (c(bg), c(side), c(list), Color::srgba(field), c(edge));
    }
    if look == "contrast" {
        (t.text, t.soft, t.faint) = if dark { (c(0xFFFFFF), c(0xE5E7EB), c(0xD1D5DB)) } else { (c(0x000000), c(0x1F2937), c(0x374151)) };
    }
    // The desert comes with its own, until someone picks another.
    let accent = if accent.is_empty() && look == "desert" { "orange" } else { accent };
    if let Some((_, _, light, night)) = ACCENTS.iter().find(|(w, ..)| *w == accent) {
        t.accent = c(if dark { *night } else { *light });
        t.on_accent = if dark { c(0x10131A) } else { c(0xFFFFFF) };
    }
    legible(&mut t, if look == "contrast" { 7.0 } else { 4.5 });
    t
}

/// A colour as a screen mixes it, each part from 0 to 1.
fn seen(c: Color) -> [f32; 3] {
    [c.r, c.g, c.b].map(|v| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
}

/// What shows when a see-through colour is laid on another.
fn laid(top: Color, a: f32, on: [f32; 3]) -> [f32; 3] {
    let top = seen(top);
    std::array::from_fn(|i| top[i] * a + on[i] * (1.0 - a))
}

/// How far apart two colours are for reading, from 1 to 21, as WCAG reckons it.
fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    let light = |c: [f32; 3]| {
        let [r, g, b] = c.map(|v| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

impl Theme {
    /// How well a color reads in a list, on it and on a tint of itself.
    pub fn reads(&self, c: Color) -> f32 {
        let tint = if self.dark { 0.22 } else { 0.13 };
        [self.list, self.side, self.bg].iter().map(|g| seen(*g)).flat_map(|g| [g, laid(c, tint, g)]).map(|g| apart(seen(c), g)).fold(21.0, f32::min)
    }

    /// A color moved only as far as it takes to be read there.
    pub fn readable(&self, c: Color) -> Color {
        // There are few of these, on few grounds, and each is asked for on every row.
        let key = [c.r, c.g, c.b, self.list.r, self.list.g, self.list.b, self.bg.r, self.soft.r].map(f32::to_bits);
        thread_local!(static KEPT: std::cell::RefCell<std::collections::HashMap<[u32; 8], Color>> = std::cell::RefCell::default());
        KEPT.with_borrow_mut(|k| *k.entry(key).or_insert_with(|| self.moved(c)))
    }

    fn moved(&self, mut c: Color) -> Color {
        let to = if self.dark { 1.0 } else { 0.0 };
        let least = if apart(seen(self.soft), seen(self.list)) >= 7.0 { 7.0 } else { 4.5 };
        for _ in 0..60 {
            if self.reads(c) >= least + 0.02 {
                break;
            }
            let step = |v: f32| v + (to - v) * 0.03;
            c = Color { r: step(c.r), g: step(c.g), b: step(c.b), a: c.a };
        }
        c
    }

    /// Everything words are set on.
    fn grounds(&self) -> [[f32; 3]; 6] {
        let bg = seen(self.bg);
        let card = laid(self.field, if self.dark { 0.06 } else { 0.045 }, bg);
        [bg, seen(self.side), seen(self.list), laid(self.field, self.field.a, bg), card, laid(self.field, self.field.a, card)]
    }

    /// The least contrast each colour of type has anywhere it's used.
    fn least(&self) -> [(&'static str, f32); 7] {
        let on = |c: Color, all: &[[f32; 3]]| all.iter().map(|g| apart(seen(c), *g)).fold(21.0, f32::min);
        let g = self.grounds();
        // What's picked is written in the accent on a tint of it.
        let tint = if self.dark { 0.2 } else { 0.11 };
        let tinted: Vec<[f32; 3]> = g[..3].iter().map(|g| laid(self.accent, tint, *g)).collect();
        [
            ("text", on(self.text, &g)), ("soft", on(self.soft, &g)), ("faint", on(self.faint, &g)), ("danger", on(self.danger, &g)), ("good", on(self.good, &g)),
            ("accent", on(self.accent, &g).min(on(self.accent, &tinted))), ("on accent", on(self.on_accent, &[seen(self.accent)])),
        ]
    }
}

/// Moves each colour of type away from what it's set on, only as far as it takes to be read there.
fn legible(t: &mut Theme, least: f32) {
    let to = if t.dark { 1.0 } else { 0.0 };
    let picks: [(usize, fn(&mut Theme) -> &mut Color); 5] = [(1, |t| &mut t.soft), (2, |t| &mut t.faint), (3, |t| &mut t.danger), (4, |t| &mut t.good), (5, |t| &mut t.accent)];
    for (i, of) in picks {
        for _ in 0..60 {
            if t.least()[i].1 >= least + 0.02 {
                break;
            }
            let c = of(t);
            let step = |v: f32| v + (to - v) * 0.03;
            *c = Color { r: step(c.r), g: step(c.g), b: step(c.b), a: c.a };
        }
    }
}

/// The colours initials are set on. White reads on all of them.
pub fn hue(n: usize) -> Color {
    const HUES: [u32; 8] = [0x2F6BD8, 0x7A4FD0, 0xB23A84, 0xB5452F, 0x93640A, 0x3C7D3A, 0x16787C, 0x55627A];
    Color::srgb(HUES[n % HUES.len()])
}

/// What messages can be read in.
pub const FACES: [(&str, &str); 4] = [("", "Standard"), ("serif", "Serif"), ("charter", "Charter"), ("mono", "Mono")];

/// The type a message is read in.
pub fn read_in(face: &str, size: f32) -> TextStyle {
    let family = match face {
        "serif" => rune::Family::Named("New York, Georgia, Times New Roman"),
        "charter" => rune::Family::Named("Charter, Georgia"),
        "mono" => rune::Family::SystemMono,
        _ => rune::Family::Sans,
    };
    TextStyle { family, line_height: size * 1.57, ..TextStyle::new(size, 400.0) }
}

pub const fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// Type for paragraphs, with room between the lines.
pub const fn leaded(size: f32, weight: f32, line: f32) -> TextStyle {
    TextStyle { line_height: line, ..TextStyle::new(size, weight) }
}

pub mod icons {
    use rune::Icon;

    macro_rules! icons {
        ($($name:ident $body:literal)*) => {
            $(pub static $name: Icon = Icon::svg(stringify!($name), concat!(
                r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#,
                $body, "</svg>"
            ));)*
        };
    }

    icons! {
        SENT r#"<path d="M3 5.500h14v9.500H3zM3.400 6l6.600 5 6.600-5"/>"#
        BLOCK r#"<circle cx="10" cy="10" r="6.700"/><path d="M5.300 5.300l9.400 9.400"/>"#
        ARCHIVE r#"<path d="M3 4.5h14v3H3zM4.2 7.5v7.2a1.3 1.3 0 0 0 1.3 1.3h9a1.3 1.3 0 0 0 1.3-1.3V7.5M8 10.5h4"/>"#
        SEARCH r#"<circle cx="9" cy="9" r="5.2"/><path d="M12.9 12.9L17 17"/>"#
        REFRESH r#"<path d="M16 10a6 6 0 1 1-1.8-4.3M16 3v3.4h-3.4"/>"#
        UNREAD r#"<rect x="3" y="5" width="14" height="10.5" rx="1.8"/><path d="M3.6 6.2L10 11l6.4-4.8"/>"#
        OUT r#"<path d="M11 3.5h5.5V9M16.2 3.8L9.5 10.5M14.5 12v3.2a1.3 1.3 0 0 1-1.3 1.3H4.8a1.3 1.3 0 0 1-1.3-1.3V6.8a1.3 1.3 0 0 1 1.3-1.3H8"/>"#
        ADD r#"<path d="M10 4.5v11M4.5 10h11"/>"#
        WRITE r#"<path d="M9 4H5.3A1.8 1.8 0 0 0 3.5 5.8v8.9a1.8 1.8 0 0 0 1.8 1.8h8.9a1.8 1.8 0 0 0 1.8-1.8V11M14.8 3.6l1.6 1.6-6.9 6.9-2.2.6.6-2.2z"/>"#
        REPLY r#"<path d="M8 5L3.5 9.5 8 14M3.8 9.5h7.7a5 5 0 0 1 5 5v1"/>"#
        REPLY_ALL r#"<path d="M6.5 5L2 9.5 6.5 14M10.5 5L6 9.5l4.500 4.500M6.300 9.500h6.200a4.500 4.500 0 0 1 4.500 4.500v1"/>"#
        FORWARD r#"<path d="M12 5l4.500 4.500L12 14M16.200 9.500H8.500a5 5 0 0 0-5 5v1"/>"#
        TRASH r#"<path d="M3.500 5.500h13M8 5.500V4a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.500M5 5.500l.7 9.800a1.300 1.300 0 0 0 1.300 1.200h6a1.300 1.300 0 0 0 1.300-1.200l.7-9.800M8.500 8.800v4.500M11.500 8.800v4.500"/>"#
        CLOCK r#"<circle cx="10" cy="10" r="6.7"/><path d="M10 6.200V10l2.600 1.800"/>"#
        INBOX r#"<path d="M3.500 11.500l2-6.500h9l2 6.500v4h-13zM3.500 11.500h4l1 2h3l1-2h4"/>"#
        UNDO r#"<path d="M7.500 4.500L4 8l3.500 3.500M4.300 8H12a4 4 0 0 1 0 8H8"/>"#
        RISE r#"<path stroke-width="1.9" d="M3 14l4.500-4.800 3 2.800L17 5.500M12.500 5.500H17V10"/>"#
        FALL r#"<path stroke-width="1.9" d="M3 6l4.500 4.800 3-2.800L17 14.500M12.500 14.500H17V10"/>"#
        TICK r#"<path stroke-width="2.2" d="M5 10.500l3.300 3.300L15 6.800"/>"#
        CLOSE r#"<path d="M6 6l8 8M14 6l-8 8"/>"#
        CLIP r#"<path d="M15.5 9.2l-5.6 5.6a3.4 3.4 0 0 1-4.8-4.8l6-6a2.3 2.3 0 0 1 3.2 3.2l-5.9 5.9a1.1 1.1 0 0 1-1.6-1.6l5.2-5.2"/>"#
        MORE r#"<path stroke-width="2" d="M5 10h.01M10 10h.01M15 10h.01"/>"#
        RULES r#"<path d="M3.5 4.5h13l-5 6v5l-3 1.500v-6.500z"/>"#
        ACTIVITY r#"<path d="M3 10h3l2-5 3.500 10L13.700 10H17"/>"#
        MONEY r#"<rect x="2.500" y="5" width="15" height="10.500" rx="1.800"/><path d="M2.500 8.500h15M5.500 12.500h3"/>"#
        ASK r#"<path d="M4.800 4h10.400A1.800 1.800 0 0 1 17 5.800v6.400a1.800 1.800 0 0 1-1.800 1.800H9.500L6 16.800V14H4.800A1.800 1.800 0 0 1 3 12.200V5.800A1.800 1.800 0 0 1 4.800 4zM8.200 7.700a1.800 1.800 0 1 1 2.500 1.600c-.5.2-.7.5-.7 1M10 11.900h.01"/>"#
        SUN r#"<circle cx="10" cy="10" r="3.200"/><path d="M10 2.800v1.700M10 15.500v1.700M2.800 10h1.700M15.500 10h1.700M4.900 4.900l1.200 1.200M13.900 13.900l1.200 1.200M4.900 15.100l1.200-1.200M13.900 6.100l1.200-1.200"/>"#
        SHIELD r#"<path d="M10 3l5.800 2v4.500c0 3.600-2.400 6.200-5.800 7.500-3.400-1.300-5.800-3.900-5.800-7.500V5zM10 7v3.500M10 13h.01"/>"#
        HOURGLASS r#"<path d="M5.500 3.500h9M5.500 16.500h9M6.500 3.500c0 3.500 3.500 4.500 3.500 6.500s-3.500 3-3.500 6.500M13.500 3.500c0 3.500-3.500 4.500-3.500 6.500s3.500 3 3.500 6.500"/>"#
        DRAFT r#"<path d="M5.300 3.500h6.200l3.500 3.500v8.200a1.300 1.300 0 0 1-1.300 1.300H5.300A1.300 1.300 0 0 1 4 15.200V4.800a1.300 1.300 0 0 1 1.300-1.300zM11.300 3.700V7H15M7 10.500h5M7 13.300h3"/>"#
        LIST r#"<path d="M3.500 5.800l1.200 1.200 2-2.300M3.500 13.300l1.200 1.200 2-2.300M10 6h6.500M10 13.500h6.500"/>"#
        PHONE r#"<path d="M6.300 3.500l1.900 3.900-1.700 1.400c.8 1.900 2.200 3.300 4.100 4.200l1.500-1.700 3.900 1.800v2.400a1.300 1.300 0 0 1-1.400 1.300C8.600 16.300 3.700 11.400 3.200 5.400a1.300 1.300 0 0 1 1.300-1.900z"/>"#
        CHAT r#"<path d="M10 4c4 0 7 2.400 7 5.500S14 15 10 15c-.8 0-1.600-.1-2.300-.3L4 16.500l.9-3.100C3.700 12.400 3 11 3 9.500 3 6.400 6 4 10 4z"/>"#
        VIDEO r#"<rect x="2.500" y="5.500" width="10.500" height="9" rx="2"/><path d="M13 9l4.500-2.500v7L13 11"/>"#
        MAP r#"<path d="M10 17s5.300-4.700 5.300-8.700a5.300 5.300 0 0 0-10.600 0C4.700 12.300 10 17 10 17z"/><circle cx="10" cy="8.300" r="1.900"/>"#
        PERSON r#"<circle cx="10" cy="7.300" r="3"/><path d="M4 16c.700-3 3-4.300 6-4.300s5.300 1.300 6 4.300"/>"#
        BUG r#"<path d="M10 3.200l7 12.800H3zM10 8v3.800M10 13.900h.01"/>"#
        CALENDAR r#"<rect x="3.200" y="4.500" width="13.600" height="12" rx="1.800"/><path d="M3.200 8.300h13.600M7 3v3M13 3v3"/>"#
        BRANCH r#"<circle cx="6" cy="5" r="1.700"/><circle cx="6" cy="15" r="1.700"/><circle cx="14" cy="6.500" r="1.700"/><path d="M6 6.700v6.600M14 8.200c0 3-3 3.300-8 3.800"/>"#
        NEWS r#"<path d="M4 4.500h9.500v10.700a1.300 1.300 0 0 0 1.300 1.300H5.300A1.300 1.300 0 0 1 4 15.200zM13.500 7.500h3v7.700a1.300 1.300 0 0 1-2.600 0M6.500 7.500h4.500M6.500 10.300h4.500M6.500 13h3"/>"#
        BOX r#"<path d="M10 2.800l6.500 3.500v7.400L10 17.200l-6.500-3.500V6.300zM3.700 6.400L10 9.800l6.300-3.400M10 9.800v7.200M6.700 4.600l6.400 3.500"/>"#
        BIN r#"<path d="M3 9.500h14v5.200a1.300 1.300 0 0 1-1.300 1.300H4.300A1.300 1.300 0 0 1 3 14.700zM3 9.500l2-5h10l2 5M8 13l4-0M8.500 6.500l3 0"/>"#
        BAG r#"<path d="M4.500 7h11l.8 9.500H3.700zM7.300 7V5.700a2.700 2.700 0 0 1 5.400 0V7"/>"#
        PLANE r#"<path d="M17 3L3 9l5 2.700L10.700 17zM8 11.700L17 3"/>"#
        TAG r#"<path d="M3.500 3.500h6l7 7-6 6-7-7zM7 7h.01"/>"#
        PEOPLE r#"<circle cx="7.500" cy="7" r="2.700"/><path d="M2.500 16c0-3 2.200-4.700 5-4.700s5 1.700 5 4.700M12.700 4.600a2.700 2.700 0 0 1 0 4.900M14.300 11.700c2 .6 3.200 2.100 3.200 4.300"/>"#
        DOWN r#"<path d="M5.500 8l4.500 4.500L14.500 8"/>"#
        SIDE r#"<rect x="3" y="4" width="14" height="12" rx="2.2"/><path d="M8 4v12M4.900 7.200h1.200M4.900 9.600h1.200"/>"#
        ARRANGE r#"<path d="M3.500 5h3M9 5h7.500M3.500 10h3M9 10h7.500M3.500 15h3M9 15h7.500"/>"#
        GIFT r#"<path d="M3.500 7h13v3.200h-13zM4.700 10.200v6.300h10.600v-6.300M10 7v9.500M10 7C8.500 3 5.500 3.500 6 5.500 6.300 6.700 8 7 10 7c2 0 3.700-.3 4-1.500C14.500 3.500 11.500 3 10 7"/>"#
        FEED r#"<path d="M4.500 9.500a6 6 0 0 1 6 6M4.500 4.500a11 11 0 0 1 11 11"/><circle cx="5.400" cy="14.600" r=".9" fill="currentColor"/>"#
        STAR r#"<path d="M10 3.200l2.100 4.300 4.700.700-3.400 3.300.800 4.700-4.200-2.200-4.200 2.200.800-4.700L3.200 8.200l4.700-.700z"/>"#
        PIN r#"<path d="M7 3h6M8 3v5l-2.500 3h9L12 8V3M10 11v6"/>"#
        GEAR r#"<path d="M4 6h7M15 6h1M4 14h1M9 14h7"/><circle cx="13" cy="6" r="1.900"/><circle cx="7" cy="14" r="1.900"/>"#
        KEYS r#"<rect x="2.500" y="5.500" width="15" height="9.500" rx="1.800"/><path d="M5.500 8.500h.01M8.500 8.500h.01M11.500 8.500h.01M14.500 8.500h.01M7 12h6"/>"#
        KEY r#"<circle cx="7" cy="13" r="3.500"/><path d="M9.500 10.500L16.500 3.500M13.500 6.500l2.300 2.300M11.700 8.300l1.500 1.500"/>"#
        BACK r#"<path d="M12 5.500L7.500 10l4.500 4.500"/>"#
        CHEVRON r#"<path d="M8 5.500l4.500 4.500L8 14.500"/>"#
        BELL r#"<path d="M5 13.500V9a5 5 0 0 1 10 0v4.500l1.300 1.500H3.700zM8.500 17h3"/>"#
        LETTER r#"<rect x="2.5" y="4.5" width="15" height="11" rx="2"/><path d="M3.2 6l6.8 5 6.8-5"/>"#
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_can_be_read_with_every_accent() {
        for dark in [false, true] {
            for (look, name) in LOOKS {
                for (accent, a, ..) in ACCENTS {
                    let least = if look == "contrast" { 7.0 } else { 4.5 };
                    let t = theme_of(dark, look, accent);
                    assert!(t.grounds()[..3].iter().all(|g| apart(seen(t.text), *g) >= 7.0), "{name}");
                    for (what, r) in t.least() {
                        // Words on the accent can't be darker than black, nor lighter than white.
                        let least = if what == "on accent" { 4.5 } else { least };
                        assert!(r >= least, "{name}, {}, {a}: {what} is {r:.2}", if dark { "dark" } else { "light" });
                    }
                }
            }
        }
        // White on the colours behind initials.
        for n in 0..8 {
            assert!(apart([1.0; 3], seen(hue(n))) >= 4.5);
        }
    }
}
