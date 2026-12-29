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
            shadow: a(0x10204033),
        }
    }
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
        TICK r#"<path stroke-width="2.2" d="M5 10.500l3.300 3.300L15 6.800"/>"#
        CLOSE r#"<path d="M6 6l8 8M14 6l-8 8"/>"#
        CLIP r#"<path d="M15.5 9.2l-5.6 5.6a3.4 3.4 0 0 1-4.8-4.8l6-6a2.3 2.3 0 0 1 3.2 3.2l-5.9 5.9a1.1 1.1 0 0 1-1.6-1.6l5.2-5.2"/>"#
        MORE r#"<path stroke-width="2" d="M5 10h.01M10 10h.01M15 10h.01"/>"#
        LETTER r#"<rect x="2.5" y="4.5" width="15" height="11" rx="2"/><path d="M3.2 6l6.8 5 6.8-5"/>"#
    }
}
