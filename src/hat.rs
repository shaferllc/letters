//! What a message is about, drawn over it: a package on its way, a bill and when it's due, an order, an offer, a trip, an
//! alert, a newsletter's stories, and the letters the Postal Service says are coming. All of it is read from the mail here.

use std::collections::HashMap;

use rune::{Beat, Color, El, LoopSpec, Pixels, Sequence, Tx, col, el, icon, row, text};

use crate::app::{App, Letter, now, plural};
use crate::closes;
use crate::hero::leaf;
use crate::sorts::Sort;
use crate::store::{Mail, Store};
use crate::theme::{Theme, font, icons, leaded};
use crate::trip;
use crate::ui::{moment, when};

const DAY: i64 = 86_400;
const WHITE: Color = Color::WHITE;
/// How many letters are taken from a digest.
const PIECES: usize = 24;
/// How big the map is, in points.
const MAP: (f32, f32) = (320.0, 150.0);

/// What's drawn over a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Hat {
    /// A package: how it's going, what's been said about it, its number and page, the day it comes, and the city it's going to.
    Box { name: String, state: &'static str, steps: Vec<(i64, &'static str)>, tracking: Option<(String, String)>, page: Option<String>, arrives: Option<i64>, city: Option<String> },
    /// A bill: what it comes to, when it's due, the ones before it, and where it's paid.
    Bill { sum: String, due: Option<i64>, before: Vec<(i64, i64)>, pay: Option<String>, paid: bool },
    /// An order: what it came to, its number, and where it can be seen.
    Order { sum: Option<String>, number: Option<String>, page: Option<String> },
    /// An offer: how much off, a code, and its last day.
    Offer { off: Option<String>, code: Option<String>, last: Option<i64> },
    /// Something that's up or down, and how it's been.
    Alert { up: bool, what: String, past: Vec<(i64, bool)> },
    /// A newsletter: minutes to read, and its stories.
    Read { minutes: usize, heads: Vec<String> },
    Trip(Vec<trip::Part>),
    /// Mail that's coming, by the Postal Service's own pictures of it.
    Post { n: usize, day: i64 },
    /// One someone wrote, for a category.
    Own(Box<crate::craft::Card>),
    /// Any of a few thousand other things.
    Else(Box<crate::craft::Card>),
}

impl Hat {
    /// What it's called in Settings, and what it's kept under when it's turned off.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Box { .. } => "deliveries",
            Self::Bill { .. } => "bills",
            Self::Order { .. } => "orders",
            Self::Offer { .. } => "offers",
            Self::Alert { .. } => "systems",
            Self::Read { .. } => "newsletters",
            Self::Trip(_) => "travel",
            Self::Post { .. } => "post",
            Self::Own(_) => "own",
            Self::Else(_) => "else",
        }
    }

    fn color(&self) -> (u32, u32) {
        match self {
            Self::Box { state, .. } if *state == "Delivered" => (0x1F8A5B, 0x0F5C52),
            Self::Box { .. } => (0xC2701C, 0x8A3A1A),
            Self::Bill { .. } => (0x1A7A56, 0x145063),
            Self::Order { .. } => (0x7C47D1, 0x4A2C9C),
            Self::Offer { .. } => (0xC22F7C, 0x7A2390),
            Self::Alert { up: true, .. } => (0x1F8A5B, 0x14605F),
            Self::Alert { .. } => (0xC22B21, 0x7A1D3B),
            Self::Read { .. } => (0x4B53C6, 0x2F3B8F),
            Self::Trip(_) => (0x2468B8, 0x3B3F9E),
            Self::Post { .. } => (0x2B4C8C, 0x1D2F63),
            Self::Own(c) | Self::Else(c) => c.color,
        }
    }
}

/// The names of them, for turning one off.
pub const ALL: [(&str, &str); 9] = [("deliveries", "Deliveries"), ("bills", "Bills"), ("orders", "Orders"), ("travel", "Travel"), ("offers", "Offers"), ("systems", "Systems"), ("newsletters", "Newsletters"), ("post", "The Postal Service’s Digest"), ("else", "Everything Else")];

// Reading

/// The city something is sent to, from an address such as "Mesa, AZ 85201".
pub fn city(body: &str) -> Option<String> {
    const STATES: &str = " AL AK AZ AR CA CO CT DE FL GA HI ID IL IN IA KS KY LA ME MD MA MI MN MS MO MT NE NV NH NJ NM NY NC ND OH OK OR PA RI SC SD TN TX UT VT VA WA WV WI WY DC PR ";
    let low = body.to_lowercase();
    // The one it's going to, when there are several.
    let from = ["ship to", "shipping address", "delivery address", "delivering to", "shipping to", "deliver to", "shipped to"].iter().filter_map(|w| low.find(w)).min().filter(|i| body.is_char_boundary(*i)).unwrap_or(0);
    for line in body[from..].lines().take(if from > 0 { 14 } else { 400 }) {
        let words: Vec<&str> = line.split_whitespace().collect();
        for (i, w) in words.iter().enumerate().skip(1) {
            let state = w.trim_end_matches([',', '.']);
            let zip = words.get(i + 1).map(|z| z.trim_matches(|c: char| !c.is_ascii_digit() && c != '-')).unwrap_or_default();
            let is_zip = zip.len() >= 5 && zip.as_bytes()[..5].iter().all(u8::is_ascii_digit);
            if state.len() != 2 || !STATES.contains(&format!(" {} ", state.to_uppercase())) || !is_zip {
                continue;
            }
            // Back to what's before the city: a comma, a number, or the start of the line.
            let mut name: Vec<&str> = Vec::new();
            for (k, x) in words[..i].iter().enumerate().rev() {
                let ends = x.ends_with(',') && k + 1 < i;
                let bare = x.trim_matches(|c: char| !c.is_alphabetic() && c != '.' && c != '\'' && c != '-');
                if ends || bare.is_empty() || x.chars().any(|c| c.is_ascii_digit()) || name.len() == 3 {
                    break;
                }
                name.insert(0, bare);
            }
            if !name.is_empty() {
                let nice = |s: &str| if s.chars().all(|c| !c.is_lowercase()) { let mut c = s.chars(); c.next().map(|f| f.to_string() + &c.as_str().to_lowercase()).unwrap_or_default() } else { s.to_string() };
                return Some(format!("{}, {}", name.iter().map(|s| nice(s)).collect::<Vec<_>>().join(" "), state.to_uppercase()));
            }
        }
    }
    None
}

/// An order's number, after words that say that's what it is.
fn order_number(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    ["order number", "order #", "order no", "order id", "confirmation number", "order:", "order ("].iter().find_map(|w| {
        let at = low.find(w)? + w.len();
        let near: String = low.get(at..)?.chars().take(48).collect();
        near.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).find(|p| p.len() >= 4 && p.chars().filter(char::is_ascii_digit).count() >= 3).map(|s| s.trim_matches('-').to_uppercase())
    })
}

/// A code to type for an offer: capitals and numbers, after words that say so.
fn promo(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    ["promo code", "coupon code", "discount code", "use code", "with code", "enter code", "code:"].iter().find_map(|w| low.match_indices(w).find_map(|(i, _)| {
        let rest = text.get(i + w.len()..)?;
        let word: String = rest.trim_start_matches(|c: char| !c.is_alphanumeric()).chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        ((4..=18).contains(&word.len()) && word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && word.chars().any(|c| c.is_ascii_uppercase())).then_some(word)
    }))
}

/// The stories in a newsletter: its headings, without the ones every issue has.
fn heads(html: &str) -> Vec<String> {
    let low = html.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    for tag in ["h1", "h2", "h3"] {
        let mut at = 0;
        while let Some(i) = low[at..].find(&format!("<{tag}")).map(|i| i + at) {
            let Some(open) = low[i..].find('>').map(|x| x + i + 1) else { break };
            let end = low[open..].find(&format!("</{tag}")).map_or(low.len(), |x| x + open);
            at = end.max(open);
            let said = crate::message::from_html(&html[open..end]).split_whitespace().collect::<Vec<_>>().join(" ");
            let n = said.chars().count();
            if (12..=110).contains(&n) && !out.iter().any(|o| o.eq_ignore_ascii_case(&said)) && !["unsubscribe", "follow us", "view in browser", "privacy"].iter().any(|w| said.to_lowercase().contains(w)) {
                out.push(said);
            }
        }
        if out.len() >= 3 {
            break;
        }
    }
    out.truncate(5);
    out
}

/// A link in a page whose words say one of these, on the sender's own site.
pub fn link_saying(html: &str, says: &[&str], address: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let home = crate::provider::domain(address);
    let base = |h: &str| h.rsplitn(3, '.').take(2).collect::<Vec<_>>().join(".");
    let mut at = 0;
    while let Some(i) = low[at..].find("<a ").map(|i| i + at) {
        let Some(shut) = low[i..].find('>').map(|x| x + i) else { break };
        at = shut;
        let end = low[shut..].find("</a").map_or(low.len(), |x| x + shut);
        let words = crate::message::from_html(&html[shut + 1..end]).to_lowercase();
        if !says.iter().any(|w| words.contains(w)) {
            continue;
        }
        let tag = &html[i..shut];
        let Some(h) = low[i..shut].find("href=").map(|h| &tag[h + 5..]) else { continue };
        let url = match h.chars().next() { Some(q @ ('"' | '\'')) => h[1..].split(q).next(), _ => h.split_whitespace().next() }.unwrap_or_default().replace("&amp;", "&");
        // Somewhere else might be anywhere, so it isn't offered as theirs.
        if crate::tls::parts(&url).is_some_and(|(h, _)| base(&h) == base(home)) {
            return Some(url);
        }
    }
    None
}

/// The pictures of letters in the Postal Service's digest, as they came.
fn pieces(html: &str) -> Vec<&str> {
    let low = html.to_ascii_lowercase();
    let mut out: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(i) = low[at..].find("<img").map(|i| i + at) {
        let end = low[i..].find('>').map_or(low.len(), |x| x + i);
        at = end.max(i + 4);
        let tag = &low[i..end];
        // What came along with a letter is an advertisement, and isn't one.
        if !tag.contains("mailpiece-image") && !tag.contains("campaign-representative-image") {
            continue;
        }
        let Some(b) = tag.find("data:image/").and_then(|d| tag[d..].find("base64,").map(|b| i + d + b + 7)) else { continue };
        let data = html[b..end].split(['"', '\'']).next().unwrap_or_default().trim();
        if data.len() > 400 && !out.contains(&data) {
            out.push(data);
        }
        if out.len() == PIECES {
            break;
        }
    }
    out
}

pub fn is_post(m: &Mail) -> bool {
    m.address.ends_with("informeddelivery.usps.com") && m.subject.to_lowercase().contains("digest")
}

/// The sums of earlier bills from the same sender, in cents, oldest first.
fn bills_before(store: &Store, m: &Mail) -> Vec<(i64, i64)> {
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (id, at) in store.ids_since(&m.address, m.received - 400 * DAY, m.received) {
        let Some(x) = store.get(id).ok().flatten().filter(|x| crate::money::is_bill(&x.subject)) else { continue };
        let body = store.body(id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
        let text: String = format!("{}\n{}", x.subject, body.chars().take(4000).collect::<String>());
        if let Some(c) = crate::money::amount(&text).and_then(|a| crate::subs::cents(&a)) {
            // One a month: a reminder isn't another bill.
            if out.last().is_none_or(|(t, _)| at - t > 12 * DAY) { out.push((at, c)) }
        }
        if out.len() == 8 {
            break;
        }
    }
    out
}

/// Reads what goes over a message: what Letters knows well first, and then anything else it's sure of.
fn read(store: &Store, l: &Letter, sort: Option<Sort>, boxes: &[crate::money::Delivery], now: i64) -> Option<Hat> {
    let m = &l.mail;
    known(store, l, sort, boxes, now).or_else(|| {
        if matches!(sort, None | Some(Sort::Offers | Sort::Letters)) {
            return None;
        }
        let before = !store.ids_since(&m.address, 0, m.received).is_empty();
        crate::plot::card(m, &l.body, &store.html(m.id).unwrap_or_default(), before, now).map(|c| Hat::Else(Box::new(c)))
    })
}

fn known(store: &Store, l: &Letter, sort: Option<Sort>, boxes: &[crate::money::Delivery], now: i64) -> Option<Hat> {
    let m = &l.mail;
    let html = store.html(m.id).unwrap_or_default();
    if is_post(m) {
        let n = pieces(&html).len();
        return (n > 0).then_some(Hat::Post { n, day: m.received });
    }
    let parts = trip::found(&html, m.id);
    if !parts.is_empty() {
        return Some(Hat::Trip(parts));
    }
    let start: String = l.body.chars().take(6000).collect();
    let text = format!("{}\n{start}", m.subject);
    let low = text.to_lowercase();
    if let Some((number, state, day)) = crate::money::ships(m, &l.body).filter(|_| matches!(sort, Some(Sort::Deliveries | Sort::Orders) | None) || crate::money::tracking(&text).is_some()) {
        // The number may be only in the link its button has.
        let number = number.or_else(|| {
            let h = html.to_ascii_lowercase();
            h.match_indices("href=").filter_map(|(i, _)| html.get(i + 6..(i + 700).min(html.len()))?.split(['"', '\'']).next()).filter(|u| ["ups.com", "usps.com", "fedex.com", "dhl.com"].iter().any(|c| u.to_lowercase().contains(c))).find_map(crate::money::tracking)
        });
        let page = if number.is_some() { None } else { link_saying(&html, &["track package", "track your", "track shipment", "track my", "track order"], &m.address) };
        let known = boxes.iter().find(|b| b.tracking.is_some() && b.tracking == number || b.id == m.id);
        let steps = known.map_or_else(|| vec![(m.received, state)], |b| b.steps.clone());
        return Some(Hat::Box {
            name: known.map_or_else(|| m.name.clone(), |b| b.name.clone()), state: known.map_or(state, |b| b.state), steps, tracking: number, page,
            arrives: known.and_then(|b| b.arrives).or(day).or_else(|| crate::money::arrives(&low, m.received)), city: city(&l.body),
        });
    }
    match sort {
        Some(Sort::Bills) => {
            let sum = crate::money::amount(&text)?;
            // What's been paid has nothing due.
            let paid = crate::money::is_paid(&low);
            let due = crate::money::due(&text, m.received).filter(|_| !paid);
            // A price by itself, in an advertisement that says "bill", isn't one.
            if !paid && due.is_none() && !crate::money::is_bill(&m.subject) && !["amount due", "balance due", "total due", "payment due"].iter().any(|w| low.contains(w)) {
                return None;
            }
            Some(Hat::Bill { sum, due, before: bills_before(store, m), pay: link_saying(&html, &["pay", "view bill", "view your bill", "view statement", "see your bill"], &m.address).filter(|_| !paid), paid })
        }
        Some(Sort::Orders | Sort::Deliveries) => {
            let (sum, number) = (crate::receipts::total(&text), order_number(&text));
            (sum.is_some() || number.is_some()).then(|| Hat::Order { sum, number, page: link_saying(&html, &["view order", "order details", "order status", "view your order", "track"], &m.address) })
        }
        Some(Sort::Offers) => {
            let (off, code, last) = (crate::glance::off(&text), promo(&text), crate::expire::last_day(&text, m.received));
            (off.is_some() || code.is_some()).then_some(Hat::Offer { off, code, last })
        }
        Some(Sort::Systems | Sort::Updates) => {
            let Some((up, what)) = closes::state(&m.subject) else {
                let (off, code) = (crate::glance::off(&text), promo(&text));
                return (off.is_some() && code.is_some()).then(|| Hat::Offer { off, code, last: crate::expire::last_day(&text, m.received) });
            };
            let mut past: Vec<(i64, bool)> = store.ids_since(&m.address, now - 30 * DAY, m.received + 1).into_iter().filter_map(|(id, at)| {
                let (u, w) = closes::state(&store.get(id).ok().flatten()?.subject)?;
                (w == what).then_some((at, u))
            }).collect();
            past.truncate(40);
            Some(Hat::Alert { up, what, past })
        }
        Some(Sort::Letters) => {
            let heads = heads(&html);
            let minutes = (l.body.split_whitespace().count() / 230).max(1);
            (heads.len() >= 2 || minutes >= 3).then_some(Hat::Read { minutes, heads })
        }
        _ => None,
    }
}

impl App {
    /// Works out what goes over each message that's open, and gets the pictures it takes.
    pub fn look_at_hats(&mut self) {
        if !self.prefs.hats {
            return;
        }
        let junky = self.is_junky();
        for i in 0..self.letters.len() {
            let l = &self.letters[i];
            let id = l.mail.id;
            // Nothing's dressed up that may be a trick, or that someone wrote.
            if self.hats.contains_key(&id) || junky || !l.mail.bulk && !is_post(&l.mail) && self.sort_of(&l.mail).is_none() || self.suspects.contains_key(&id) || self.strange.contains_key(&id) || self.in_junk(id) || l.extra.event.is_some() || l.code.is_some() || self.is_mine(&l.mail.account, &l.mail.address) {
                continue;
            }
            let (sort, m) = (self.sort_of(&l.mail), l.mail.clone());
            if self.craft_hat(&m, sort) {
                self.hats.insert(id, None);
                continue;
            }
            let hat = self.usual_hat(&self.letters[i]);
            match &hat {
                Some(Hat::Box { city: Some(c), .. }) if self.prefs.maps => { let c = c.clone(); self.get_map(c) }
                Some(Hat::Post { .. }) => self.get_pieces(id),
                _ => {}
            }
            self.hats.insert(id, hat);
        }
    }

    /// The card a message has without one of someone's own.
    pub fn usual_hat(&self, l: &Letter) -> Option<Hat> {
        read(&self.store, l, self.sort_of(&l.mail), &self.boxes, now()).filter(|h| !self.prefs.hats_off.iter().any(|o| o == h.word()))
    }

    /// Has the Mac draw a map of a city. Only the city and state are asked about, and each once.
    fn get_map(&mut self, city: String) {
        if self.maps.contains_key(&city) {
            return;
        }
        self.maps.insert(city.clone(), None);
        let Some(handle) = self.handle.clone() else { return };
        let dark = self.prefs.theme == "dark";
        std::thread::spawn(move || {
            let ask = serde_json::json!({"place": city, "width": MAP.0, "height": MAP.1, "dark": dark});
            let Ok(out) = crate::agenda::helper(&["map".into()], Some(ask.to_string())) else { return };
            let (w, h) = ((MAP.0 * 2.0) as u32, (MAP.1 * 2.0) as u32);
            if out.len() == (w * h * 4) as usize {
                handle.update(move |s: &mut App, tx| { s.maps.insert(city, Some(Pixels::from_rgba(w, h, out))); tx.animated(); });
            }
        });
    }

    /// Unpacks the pictures of letters in a digest.
    fn get_pieces(&mut self, id: i64) {
        let Some(handle) = self.handle.clone().filter(|_| !self.pieces.contains_key(&id)) else { return };
        self.pieces.insert(id, Vec::new());
        let html = self.store.html(id).unwrap_or_default();
        std::thread::spawn(move || {
            let ask = serde_json::json!({"pictures": pieces(&html), "width": 640});
            let Ok(out) = crate::agenda::helper(&["pictures".into()], Some(ask.to_string())) else { return };
            // Each is its width and height, and then its dots.
            let (mut all, mut at) = (Vec::new(), 0);
            while let Some(h) = out.get(at..at + 8) {
                let n = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                let (w, h) = (n(&h[..4]), n(&h[4..]));
                let size = w as usize * h as usize * 4;
                let Some(dots) = out.get(at + 8..at + 8 + size).filter(|_| (1..=1400).contains(&w) && (1..=1400).contains(&h)) else { break };
                all.push((Pixels::from_rgba(w, h, dots.to_vec()), h as f32 / w as f32));
                at += 8 + size;
            }
            handle.update(move |s: &mut App, tx| { s.pieces.insert(id, all); tx.animated(); });
        });
    }

    fn turn_off_hat(&mut self, word: &'static str, tx: &mut Tx) {
        self.prefer(|p| if !p.hats_off.iter().any(|o| o == word) { p.hats_off.push(word.into()) }, tx);
        self.hats.clear();
        let name = ALL.iter().find(|(w, _)| *w == word).map_or("", |(_, n)| n);
        self.say(&format!("No more cards on {name}. Settings, Reading brings them back"));
    }
}

// Drawing

static BOB: [Beat; 3] = [Beat::new(0.0), Beat::new(0.9).translate(0.0, -4.0), Beat::new(1.8)];
pub fn bobs() -> LoopSpec {
    LoopSpec::sequence(Sequence::new(&BOB))
}

pub fn sways() -> LoopSpec {
    LoopSpec::sequence(Sequence::new(&TURN))
}

static TURN: [Beat; 3] = [Beat::new(0.0).rotate(-0.06), Beat::new(1.1).rotate(0.06), Beat::new(2.2).rotate(-0.06)];

/// Keeps something going, unless movement is off.
pub fn goes(app: &App, e: El, how: LoopSpec) -> El {
    if app.prefs.motion == "none" { e } else { crate::lively::goes(app, e, how) }
}

fn pale(s: impl Into<String>, size: f32, weight: f32) -> El {
    text(s.into()).font(font(size, weight)).color(WHITE)
}

/// A button on the colored part.
fn act(key: String, name: &str, strong: bool) -> El {
    row().key(key).role("button").label(name.to_string()).focusable(true).h(30.0).px(13.0).center().radius(9.0).press_scale(0.95)
        .fill(if strong { WHITE } else { WHITE.alpha(0.17) }).hover(if strong { WHITE.alpha(0.88) } else { WHITE.alpha(0.28) })
        .child(text(name.to_string()).font(font(12.5, 650.0)).color(if strong { Color::srgb(0x1B1D22) } else { WHITE }))
}

/// The road from the shop to the door, with the package where it is.
fn road(app: &App, w: f32, state: &str) -> El {
    let at = match state { "Delivered" => 3, "Out for delivery" => 2, _ => 1 };
    let stops = [(&icons::BAG, "Ordered"), (&icons::BOX, "Shipped"), (&icons::SENT, "Out today"), (&icons::INBOX, "At your door")];
    let (edge, line) = (34.0, 27.0);
    let step = (w - edge * 2.0) / 3.0;
    let x = |i: usize| edge + step * i as f32;
    let still = at == 3 || app.prefs.motion == "none" || app.lively.resting;
    // It drives from the stop it's left toward the one it's going to, over and over.
    let from = x(at) - 11.0;
    let truck = el().size(22.0, 22.0).radius(11.0).center().fill(WHITE).shadow(1.0, 6.0, Color::srgb(0).alpha(0.35)).child(icon(if at == 3 { &icons::TICK } else { &icons::BOX }, 13.0).color(Color::srgb(0x1B1D22)));
    let truck = if still { truck } else { truck.looping(LoopSpec::slide(3.4, [0.0, 0.0], [step - 30.0, 0.0]).fps(40.0)) };
    el().w(w).h(66.0).a11y_hidden()
        .child(el().pin(Some(edge), Some(line), None, None).w(w - edge * 2.0).h(3.0).radius(1.5).fill(WHITE.alpha(0.25)))
        .child(el().pin(Some(edge), Some(line), None, None).w(step * at as f32).h(3.0).radius(1.5).fill(WHITE.alpha(0.95)))
        // Lights that run along the part that's left.
        .children((!still).then(|| el().pin(Some(x(at)), Some(line), None, None).w(step).h(3.0).clip_rounded(1.5).child(el().w(26.0).h(3.0).radius(1.5).fill(WHITE.alpha(0.8)).looping(LoopSpec::slide(1.3, [-26.0, 0.0], [step, 0.0]).fps(40.0)))))
        .children(stops.iter().enumerate().map(|(i, (glyph, name))| {
            let past = i <= at;
            col().pin(Some(x(i) - 40.0), Some(line - 11.0), None, None).w(80.0).items_center().gap(5.0)
                .child(el().size(25.0, 25.0).radius(12.5).center().fill(if past { WHITE } else { WHITE.alpha(0.22) }).child(icon(glyph, 13.0).color(if past { Color::srgb(0x1B1D22) } else { WHITE })))
                .child(text(*name).font(font(11.0, if i == at { 700.0 } else { 500.0 })).color(WHITE.alpha(if past { 1.0 } else { 0.7 })))
        }))
        .child(el().pin(Some(from), Some(line - 9.5), None, None).child(if at == 3 { truck } else { truck }))
}

/// What's drawn over a message, if anything is.
pub fn over(app: &App, t: &Theme, l: &Letter) -> Option<El> {
    let hat = app.hats.get(&l.mail.id)?.as_ref()?;
    Some(draw(app, t, hat, &l.mail, (app.reading_room() - 64.0).clamp(280.0, 760.0), false).mt(14.0))
}

/// A card. `tried` is for one that's only being looked at.
pub fn draw(app: &App, t: &Theme, hat: &Hat, mail: &crate::store::Mail, w: f32, tried: bool) -> El {
    let (id, now) = (mail.id, now());
    let roomy = w > 470.0;
    let (a, b) = hat.color();
    let key = |s: &str| format!("hat-{s}-{id:x}");
    let name = |s: &str| pale(s.to_string(), 12.0, 600.0);
    let word = hat.word();
    let more = {
        let at = key("more");
        el().key(at.clone()).role("button").label("About this card").help("About this card").focusable(true).size(26.0, 24.0).center().radius(7.0).hover(WHITE.alpha(0.2)).child(icon(&icons::MORE, 14.0).color(WHITE))
            .on_press(move |_: &mut App, tx: &mut Tx| {
                let called = ALL.iter().find(|(w, _)| *w == word).map_or("These", |(_, n)| n);
                let menu = rune::PopupMenu::new().item(rune::PopupItem::new("off", format!("No Cards on {called}"))).item(rune::PopupItem::new("set", "Card Settings…"));
                let menu = if word == "own" { rune::PopupMenu::new().item(rune::PopupItem::new("change", "Change This Card…")) } else { menu };
                tx.popup_menu(menu, at.as_str(), move |s: &mut App, picked, tx| match picked {
                    Some("off") => s.turn_off_hat(word, tx),
                    Some("change") => {
                        let sort = s.store.get(id).ok().flatten().and_then(|m| s.sort_of(&m));
                        s.open_settings_at(crate::settings::Pane::Sorting, tx);
                        if let Some(k) = sort { s.open_bench(k, tx) }
                    }
                    Some(_) => s.open_settings_at(crate::settings::Pane::Reading, tx),
                    None => {}
                });
            })
    };
    let head = |small: String, big: String, side: Option<El>| row().w_full().gap(14.0).items_center()
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(name(&small).truncate().w_full()).child(text(big).font(leaded(if roomy { 25.0 } else { 20.0 }, 750.0, 31.0)).color(WHITE).wrap().max_lines(2).w_full()))
        .children(side);
    let acts = |all: Vec<El>| row().w_full().gap(8.0).pt(4.0).flex_wrap().children(all);
    let day = |at: i64| { let d = (crate::cal::midnight(at) - crate::cal::midnight(now)).div_euclid(DAY); match d { 0 => "today".to_string(), 1 => "tomorrow".into(), -1 => "yesterday".into(), n if n > 1 => format!("in {n} days"), n => format!("{} ago", plural(-n as usize, "day")) } };
    let inside = match hat {
        Hat::Box { name: from, state, steps, tracking, page, arrives, city } => {
            let big = match (*state, arrives) {
                ("Delivered", _) => "It’s here".to_string(),
                ("Out for delivery", _) => "Out for delivery".into(),
                (_, Some(at)) if *at >= crate::cal::midnight(now) => format!("Arrives {}", day(*at)),
                (_, Some(_)) => "Running late".into(),
                _ => "On its way".into(),
            };
            let carrier = tracking.as_ref().map(|(_, u)| if u.contains("ups.com") { "UPS" } else if u.contains("usps") { "USPS" } else if u.contains("fedex") { "FedEx" } else { "DHL" });
            let small = [Some(format!("From {from}")), carrier.map(String::from), city.as_ref().map(|c| format!("To {c}"))].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
            let map = city.as_ref().and_then(|c| app.maps.get(c).cloned().flatten()).map(|p| el().w(if roomy { 200.0 } else { w - 40.0 }).h(94.0).clip_rounded(11.0).test_id(crate::shy::PICTURE)
                .child(el().w(200.0).h(94.0).pixels(&p)));
            let said = col().grow(1.0).min_w(0.0).gap(4.0).children(steps.iter().rev().take(3).map(|(at, s)| row().w_full().gap(8.0).items_center().child(el().size(6.0, 6.0).radius(3.0).fill(WHITE)).child(pale(*s, 12.5, 600.0)).child(text(moment(*at)).font(font(12.0, 450.0)).color(WHITE.alpha(0.8)))))
                .children(tracking.as_ref().map(|(n, _)| text(n.clone()).font(font(12.0, 500.0)).color(WHITE.alpha(0.85)).truncate().selectable(true).w_full().pt(2.0)));
            let mut does = Vec::new();
            if let Some((n, url)) = tracking {
                let (n, url, by) = (n.clone(), url.clone(), carrier.unwrap_or("the Carrier"));
                does.push(act(key("track"), &format!("Track With {by}"), true).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&url).ok(); }));
                does.push(act(key("copy"), "Copy Number", false).on_press(move |s: &mut App, tx: &mut Tx| { tx.copy(&n); s.say("Copied the tracking number"); }));
            }
            if let Some(url) = page.clone() {
                does.push(act(key("track"), "Track Package", true).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&url).ok(); }));
            }
            col().w_full().gap(12.0).child(head(small, big, arrives.map(|at| leaf(t, at, Color::srgb(a), 52.0)))).child(road(app, w - 40.0, state)).child(if roomy { row().w_full().gap(16.0).items_start().child(said).children(map) } else { col().w_full().gap(10.0).child(said).children(map) }).child(acts(does))
        }
        Hat::Bill { sum, due, before, pay, paid } => {
            let cents = crate::subs::cents(sum).unwrap_or(0);
            // It's kept as the start of a day by no clock in particular, and is shown by this one's.
            let due = &due.map(|d| d - i64::from(rune::LocalTime::at(d * 1000).offset));
            let small = match due { Some(d) if *d < now - DAY => format!("{} · was due {}", mail.name, when(*d)), Some(d) => format!("{} · due {}", mail.name, day(*d)), None if *paid => format!("Paid · {}", mail.name), None => mail.name.clone() };
            // Each bill before this one, so a jump is seen at once.
            let most = before.iter().map(|b| b.1).chain([cents]).max().unwrap_or(1).max(1) as f32;
            let bars = (before.len() > 1).then(|| row().h(58.0).gap(6.0).items_end().children(before.iter().map(|b| (b.0, b.1, false)).chain([(mail.received, cents, true)]).enumerate().map(|(i, (at, c, this))| {
                let h = (46.0 * c as f32 / most).max(4.0);
                col().gap(3.0).items_center().child(el().key(format!("bar-{id:x}-{i}")).w(14.0).h(h).radius(4.0).fill(if this { WHITE } else { WHITE.alpha(0.4) }).help(format!("{}, {}", when(at), crate::subs::dollars(c))).help_delay(0.0).transition(rune::Transition::offset(0.0, 26.0).combined(rune::Transition::opacity())))
                    .child(text(crate::ui::month(rune::LocalTime::at(at * 1000).month)[..1].to_string()).font(font(9.5, 600.0)).color(WHITE.alpha(0.8)))
            })));
            let change = before.last().map(|(_, c)| cents - c).filter(|d| d.abs() >= 50).map(|d| format!("{} {} than last time", crate::subs::dollars(d.abs()), if d > 0 { "more" } else { "less" }));
            let left = due.map(|d| {
                let (from, to) = (mail.received, d + DAY);
                let part = ((now - from) as f32 / (to - from).max(1) as f32).clamp(0.02, 1.0);
                el().w_full().h(6.0).radius(3.0).fill(WHITE.alpha(0.22)).child(el().w((w - 40.0) * part).h(6.0).radius(3.0).fill(WHITE))
            });
            let done = app.is_done_with("Bill", id);
            let mut does = Vec::new();
            if let Some(url) = pay.clone() {
                does.push(act(key("pay"), "Pay on Their Site", !done).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&url).ok(); }));
            }
            if due.is_some() {
                does.push(act(key("paid"), if done { "Paid" } else { "Mark as Paid" }, false).on_press(move |s: &mut App, tx: &mut Tx| if !s.is_done_with("Bill", id) { s.done_with("Bill", id); s.poke(tx); s.done("Marked as paid"); }));
                let (thread, at) = (mail.thread, due.unwrap_or(now) - DAY + 9 * 3600);
                if at > now { does.push(act(key("remind"), "Remind Me the Day Before", false).on_press(move |s: &mut App, _: &mut Tx| s.remind(thread, at))) }
            }
            col().w_full().gap(12.0).child(head(small, sum.clone(), bars.or_else(|| due.map(|d| leaf(t, d, Color::srgb(a), 52.0))).or_else(|| paid.then(|| tick(app, a))))).children(left).children(change.map(|c| pale(c, 12.5, 550.0))).children((!does.is_empty()).then(|| acts(does)))
        }
        Hat::Order { sum, number, page } => {
            let mut does = Vec::new();
            if let Some(url) = page.clone() { does.push(act(key("order"), "View Order", true).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&url).ok(); })) }
            if let Some(n) = number.clone() { does.push(act(key("number"), "Copy Order Number", false).on_press(move |s: &mut App, tx: &mut Tx| { tx.copy(&n); s.say("Copied the order number"); })) }
            let bag = goes(app, el().size(58.0, 58.0).center().child(icon(&icons::BAG, 40.0).color(WHITE)), LoopSpec::sequence(Sequence::new(&TURN)));
            col().w_full().gap(10.0).child(head([Some(mail.name.clone()), number.as_ref().map(|n| format!("Order {n}"))].into_iter().flatten().collect::<Vec<_>>().join("  ·  "), sum.clone().unwrap_or_else(|| "Your order".into()), Some(bag))).child(acts(does))
        }
        Hat::Offer { off, code, last } => {
            let ends = last.map(|d| d - (now + i64::from(rune::LocalTime::at(now * 1000).offset)).div_euclid(DAY));
            let small = match ends { Some(n) if n < 0 => format!("{} · this has ended", mail.name), Some(0) => format!("{} · ends today", mail.name), Some(1) => format!("{} · ends tomorrow", mail.name), Some(n) => format!("{} · {} left", mail.name, plural(n as usize, "day")), None => mail.name.clone() };
            let tag = goes(app, el().size(58.0, 58.0).center().child(icon(&icons::TAG, 40.0).color(WHITE)), LoopSpec::sequence(Sequence::new(&TURN)));
            let mut does = Vec::new();
            if let Some(c) = code.clone() { does.push(act(key("code"), &format!("Copy {c}"), true).on_press(move |s: &mut App, tx: &mut Tx| { tx.copy(&c); s.poke(tx); s.say("Copied the code"); })) }
            col().w_full().gap(10.0).child(head(small, off.clone().unwrap_or_else(|| "An offer".into()), Some(tag))).child(acts(does))
        }
        Hat::Alert { up, what, past } => {
            let light = el().size(54.0, 54.0).center()
                .child(goes(app, el().pin(Some(7.0), Some(7.0), None, None).size(40.0, 40.0).radius(20.0).fill(WHITE.alpha(0.25)), LoopSpec::scale(if *up { 2.6 } else { 1.1 }, 0.0, 0.8, 1.3)))
                .child(el().size(24.0, 24.0).radius(12.0).center().fill(WHITE).child(icon(if *up { &icons::TICK } else { &icons::BUG }, 14.0).color(Color::srgb(a))));
            // A month as a line of days, each up or down by what was said then.
            let days = (past.len() > 1).then(|| row().w_full().h(24.0).gap(2.0).items_end().children((0..30).map(|d| {
                let (from, to) = (now - (30 - d) * DAY, now - (29 - d) * DAY);
                let downs = past.iter().filter(|(at, u)| !u && (from..to).contains(at)).count();
                el().grow(1.0).h(if downs > 0 { 24.0 } else { 9.0 }).radius(2.0).fill(if downs > 0 { WHITE } else { WHITE.alpha(0.3) })
            })));
            let lasted = (*up).then(|| past.iter().filter(|(at, u)| !u && *at < mail.received).max_by_key(|p| p.0).map(|p| (mail.received - p.0) / 60)).flatten().filter(|m| *m < 2 * 1440)
                .map(|m| format!("Back after {}", if m < 60 { plural(m.max(1) as usize, "minute") } else { format!("{} h {} min", m / 60, m % 60) }));
            let downs = past.iter().filter(|p| !p.1).count();
            col().w_full().gap(10.0).child(head(format!("{what} · {}", moment(mail.received)), if *up { "Back up".into() } else { "Down".into() }, Some(light))).children(lasted.map(|s| pale(s, 12.5, 550.0))).children(days.map(|d| col().w_full().gap(4.0).child(d).child(text(format!("Down {} in 30 days", if downs == 1 { "once".to_string() } else { format!("{downs} times") })).font(font(11.5, 500.0)).color(WHITE.alpha(0.85)))))
        }
        Hat::Read { minutes, heads } => {
            let does = vec![act(key("reader"), "Reader View", true).on_press(|s: &mut App, tx: &mut Tx| s.command("clean", tx)), act(key("later"), "Read Later", false).on_press(|s: &mut App, tx: &mut Tx| s.command("aside", tx))];
            col().w_full().gap(10.0).child(head(format!("{} · {minutes} min to read", mail.name), if heads.is_empty() { mail.subject.clone() } else { "In this issue".into() }, None))
                .child(col().w_full().gap(5.0).children(heads.iter().enumerate().map(|(i, h)| row().w_full().gap(10.0).items_center().child(el().size(20.0, 20.0).radius(10.0).center().fill(WHITE.alpha(0.2)).child(pale((i + 1).to_string(), 11.0, 700.0))).child(pale(h.clone(), 13.5, 600.0).truncate().grow(1.0).min_w(0.0)))))
                .child(acts(does))
        }
        Hat::Trip(parts) => {
            let p = &parts[0];
            let kind = match p.kind { trip::Kind::Flight => ("Flight", &icons::PLANE), trip::Kind::Train => ("Train", &icons::MAP), trip::Kind::Hotel => ("Stay", &icons::BOX), trip::Kind::Car => ("Car", &icons::KEY) };
            // These are clock readings where it happens, kept as if that clock were this one's.
            let here = p.starts - i64::from(rune::LocalTime::at(p.starts * 1000).offset);
            let plane = el().w(w - 40.0).h(30.0).a11y_hidden()
                .child(el().pin(Some(8.0), Some(14.0), None, None).w(w - 56.0).h(2.0).fill(WHITE.alpha(0.35)))
                .child(el().pin(Some(2.0), Some(9.0), None, None).size(12.0, 12.0).radius(6.0).fill(WHITE)).child(el().pin(Some(w - 54.0), Some(9.0), None, None).size(12.0, 12.0).radius(6.0).fill(WHITE))
                .child({ let e = el().pin(Some(14.0), Some(4.0), None, None).size(22.0, 22.0).center().child(icon(kind.1, 20.0).color(WHITE)); if app.prefs.motion == "none" || app.lively.resting { e } else { e.looping(LoopSpec::slide(5.0, [0.0, 0.0], [w - 92.0, 0.0]).fps(40.0)) } });
            let mut does = vec![act(key("trips"), "See the Trip", true).on_press(|s: &mut App, tx: &mut Tx| s.command("trips", tx))];
            if !p.code.is_empty() { let c = p.code.clone(); does.push(act(key("booking"), &format!("Copy {c}"), false).on_press(move |s: &mut App, tx: &mut Tx| { tx.copy(&c); s.say("Copied the booking code"); })) }
            col().w_full().gap(10.0).child(head(format!("{} · {}", kind.0, p.name), if p.place.is_empty() { p.name.clone() } else { p.place.clone() }, Some(leaf(t, here, Color::srgb(a), 52.0)))).child(plane)
                .child(col().w_full().gap(4.0).children(parts.iter().take(4).map(|p| { let at = p.starts - i64::from(rune::LocalTime::at(p.starts * 1000).offset); pale(format!("{}  {}", moment(at), if p.place.is_empty() { &p.name } else { &p.place }), 12.5, 550.0).truncate().w_full() })))
                .child(acts(does))
        }
        Hat::Own(c) => own(app, t, c, &format!("{id:x}"), w, Vec::new()),
        Hat::Else(c) => {
            // A day that can go on the calendar.
            let visit = if app.visit.as_ref().is_none_or(|v| v.id != id) { Vec::new() } else if app.on_calendar().contains(&id) {
                vec![act(key("show"), "On Your Calendar", true).on_press(|s: &mut App, tx: &mut Tx| s.show_visit(tx))]
            } else {
                vec![act(key("add"), "Add to Calendar", true).on_press(|s: &mut App| s.add_visit()), act(key("change"), "Change First…", false).on_press(|s: &mut App, tx: &mut Tx| s.change_visit(tx))]
            };
            own(app, t, c, &format!("{id:x}"), w, visit)
        }
        Hat::Post { n, day: at } => {
            let all = app.pieces.get(&id).map(Vec::as_slice).unwrap_or_default();
            let wide = if roomy { ((w - 40.0 - 16.0) / 2.0).floor().min(330.0) } else { w - 44.0 };
            let today = crate::cal::midnight(*at) == crate::cal::midnight(now);
            let box_ = goes(app, el().size(56.0, 56.0).center().child(icon(&icons::INBOX, 40.0).color(WHITE)), LoopSpec::sequence(Sequence::new(&BOB)));
            // The letters themselves, dealt out like the post, each straightening and lifting when it's pointed at.
            let letters = (!all.is_empty()).then(|| row().w_full().gap(12.0).py(8.0).flex_wrap().children(all.iter().enumerate().map(|(i, (p, tall))| {
                let lean = [-0.022, 0.016, -0.012, 0.024, 0.01][i % 5];
                el().key(format!("piece-{id:x}-{i}")).w(wide).h((wide * tall).min(210.0)).clip_rounded(5.0).fill(WHITE).shadow(3.0, 12.0, Color::srgb(0).alpha(0.35)).rotate(lean).hover_scale(1.06).hover_motion(rune::Spring::new(0.25, 0.3), rune::Spring::new(0.3, 0.1))
                    .transition(rune::Transition::offset(0.0, 40.0).combined(rune::Transition::opacity())).test_id(crate::shy::PICTURE)
                    .child(el().w(wide).h(wide * tall).pixels(p))
            })));
            col().w_full().gap(8.0).child(head(format!("The Postal Service · {}", when(*at)), format!("{} {}", plural(*n, "letter"), if today { "coming today" } else { "came that day" }), Some(box_)))
                .child(letters.unwrap_or_else(|| row().w_full().h(70.0).gap(10.0).items_center().children((0..(*n).min(5)).map(|i| el().w(92.0).h(58.0).radius(4.0).fill(WHITE.alpha(0.85)).rotate([-0.03, 0.02, -0.01, 0.03, 0.0][i]).child(el().pin(Some(8.0), Some(26.0), None, None).w(44.0).h(3.0).fill(Color::srgb(a).alpha(0.5))).child(el().pin(None, Some(6.0), Some(6.0), None).size(14.0, 16.0).radius(2.0).fill(Color::srgb(a).alpha(0.6)))))))
        }
    };
    el().key(key("card")).role("group").label("What this message is about").w_full().clip_rounded(16.0).radius(16.0).gradient(Color::srgb(a), Color::srgb(b)).transition(rune::Transition::offset(0.0, -10.0).combined(rune::Transition::opacity()))
        .child(el().pin(None, Some(-50.0), Some(-30.0), None).size(190.0, 190.0).radius(95.0).fill(WHITE.alpha(0.06)).a11y_hidden())
        .child(el().pin(Some(-40.0), None, None, Some(-70.0)).size(150.0, 150.0).radius(75.0).fill(WHITE.alpha(0.05)).a11y_hidden())
        .child(col().w_full().px(20.0).pt(16.0).pb(16.0).child(inside))
        .children((!tried).then(|| el().pin(None, None, Some(7.0), Some(7.0)).child(more)))
}

/// Bits of paper that come down over a card, for something worth it.
fn confetti(app: &App, w: f32) -> El {
    const C: [u32; 5] = [0xFACC15, 0xF472B6, 0x67E8F9, 0xA3E635, 0xFFFFFF];
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert().a11y_hidden().children((0..22_usize).map(|i| {
        let x = (i * 47 % 101) as f32 / 101.0 * w;
        el().key(format!("bit-{i}")).pin(Some(x), Some(-14.0 - (i * 31 % 60) as f32), None, None).child(goes(app, el().w(6.0).h(if i % 3 == 0 { 6.0 } else { 10.0 }).radius(if i % 3 == 0 { 3.0 } else { 1.5 }).rotate(i as f32).fill(Color::srgb(C[i % 5]).alpha(0.9)),
            LoopSpec::slide(3.2 + (i * 13 % 17) as f64 / 7.0, [0.0, 0.0], [(i as f32 - 11.0) * 2.5, 330.0])))
    }))
}

/// A card someone wrote.
fn own(app: &App, t: &Theme, c: &crate::craft::Card, key: &str, w: f32, first: Vec<El>) -> El {
    use crate::craft::Does;
    let led = !first.is_empty();
    let roomy = w > 470.0;
    let moves = |e: El| match c.motion.as_str() {
        "sway" => goes(app, e, sways()),
        "bob" => goes(app, e, bobs()),
        "pulse" => goes(app, e, LoopSpec::scale(2.6, 0.0, 0.94, 1.08)),
        "spin" => goes(app, e, LoopSpec::rotation(6.0)),
        _ => e,
    };
    let glyph = crate::kinds::ICONS.iter().find(|(n, _)| n.eq_ignore_ascii_case(&c.icon)).map(|(_, i)| *i);
    let face = (!c.icon.is_empty() && !c.icon.is_ascii()).then(|| moves(el().size(56.0, 56.0).center().child(text(c.icon.clone()).font(font(40.0, 400.0)))));
    let side = face.or_else(|| c.day.map(|d| leaf(t, d, Color::srgb(c.color.0), 52.0)).or_else(|| glyph.map(|g| moves(el().size(54.0, 54.0).center().child(icon(g, 38.0).color(WHITE))))));
    let most = c.chart.iter().map(|b| b.1.abs()).fold(0.0_f32, f32::max).max(f32::MIN_POSITIVE);
    let bars = (!c.chart.is_empty()).then(|| row().w_full().h(74.0).gap(if c.chart.len() > 12 { 3.0 } else { 7.0 }).items_end().children(c.chart.iter().enumerate().map(|(i, (name, v))| {
        let last = i + 1 == c.chart.len();
        col().grow(1.0).max_w(44.0).min_w(0.0).gap(3.0).items_center()
            .child(el().key(format!("own-bar-{key}-{i}")).w_full().h((54.0 * v.abs() / most).max(3.0)).radius(4.0).fill(WHITE.alpha(if last { 1.0 } else { 0.42 })).help(format!("{name}: {v}")).help_delay(0.0).transition(rune::Transition::offset(0.0, 26.0).combined(rune::Transition::opacity())))
            .child(text(name.clone()).font(font(10.0, 600.0)).color(WHITE.alpha(0.85)).truncate())
    })));
    let n = c.steps.len();
    let steps = (n > 0).then(|| row().w_full().items_start().children(c.steps.iter().enumerate().map(|(i, s)| {
        let done = i < c.at;
        let line = |on: bool, shown: bool| el().grow(1.0).h(3.0).radius(1.5).fill(WHITE.alpha(if !shown { 0.0 } else if on { 0.95 } else { 0.28 }));
        col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(5.0).items_center()
            .child(row().w_full().items_center().child(line(done, i > 0)).child(el().size(18.0, 18.0).radius(9.0).center().fill(WHITE.alpha(if done { 1.0 } else { 0.28 })).children(done.then(|| icon(&icons::TICK, 11.0).color(Color::srgb(c.color.0))))).child(line(i + 1 < c.at, i + 1 < n)))
            .child(text(s.clone()).font(font(11.5, 600.0)).color(WHITE.alpha(if done { 1.0 } else { 0.8 })).truncate())
    })));
    let does = first.into_iter().chain(c.buttons.iter().enumerate().map(|(i, (name, does))| {
        let does = does.clone();
        let b = act(format!("own-{key}-{i}"), name, i == 0 && !led);
        let b = if let Does::Open(u) = &does { b.help(crate::tls::parts(u).map_or_else(String::new, |(h, _)| format!("Opens {h}"))).help_delay(0.0) } else { b };
        b.on_press(move |s: &mut App, tx: &mut Tx| match &does {
            Does::Open(u) => { tx.open_url(u).ok(); }
            Does::Copy(c) => { tx.copy(c); s.say("Copied"); }
        })
    })).collect::<Vec<_>>();
    let body = col().w_full().gap(12.0)
        .children((!c.title.is_empty() || !c.about.is_empty() || side.is_some()).then(|| row().w_full().gap(14.0).items_center()
            .child(col().grow(1.0).min_w(0.0).gap(2.0).children((!c.about.is_empty()).then(|| pale(c.about.clone(), 12.0, 600.0).truncate().w_full())).children((!c.title.is_empty()).then(|| text(c.title.clone()).font(leaded(if roomy { 25.0 } else { 20.0 }, 750.0, 31.0)).color(WHITE).wrap().max_lines(3).w_full())))
            .children(side)))
        .children((!c.note.is_empty()).then(|| text(c.note.clone()).font(leaded(13.0, 500.0, 18.0)).color(WHITE).wrap().w_full()))
        .children(c.scene.as_ref().filter(|_| !c.behind).map(|(tall, all)| crate::craft::scene(app, w - 40.0, *tall, all)))
        .children(steps).children(bars)
        .children(c.progress.map(|p| el().w_full().h(7.0).radius(3.5).fill(WHITE.alpha(0.22)).child(el().w((w - 40.0) * p).h(7.0).radius(3.5).fill(WHITE))))
        .children((!c.facts.is_empty()).then(|| row().w_full().gap(18.0).flex_wrap().children(c.facts.iter().map(|(n, v)| col().gap(1.0).max_w(w - 40.0).child(text(n.clone()).font(font(11.0, 600.0)).color(WHITE.alpha(0.85))).child(text(v.clone()).font(font(14.0, 650.0)).color(WHITE).truncate())))))
        .children((!c.list.is_empty()).then(|| col().w_full().gap(5.0).children(c.list.iter().map(|s| row().w_full().gap(8.0).items_start().child(el().size(5.0, 5.0).radius(2.5).mt(7.0).fill(WHITE)).child(text(s.clone()).font(leaded(13.0, 500.0, 19.0)).color(WHITE).wrap().grow(1.0).flex_basis(0.0))))))
        .children((!does.is_empty()).then(|| row().w_full().gap(8.0).pt(2.0).flex_wrap().children(does)));
    // What's behind it goes to the card's edges, which the words keep away from.
    let behind = c.scene.as_ref().filter(|_| c.behind).map(|(tall, all)| el().pin(Some(-20.0), Some(-16.0), None, None).inert().child(crate::craft::scene(app, w, tall.max(190.0), all)));
    let body = if let Some(b) = behind { el().w_full().child(b).child(body) } else { body };
    if c.motion == "confetti" { el().w_full().child(body).child(confetti(app, w - 40.0)) } else { body }
}

/// A tick in a ring that spreads and fades, for what's settled.
fn tick(app: &App, a: u32) -> El {
    el().size(54.0, 54.0).center().a11y_hidden()
        .child(goes(app, el().pin(Some(7.0), Some(7.0), None, None).size(40.0, 40.0).radius(20.0).fill(WHITE.alpha(0.25)), LoopSpec::scale(2.6, 0.0, 0.8, 1.3)))
        .child(el().size(24.0, 24.0).radius(12.0).center().fill(WHITE).child(icon(&icons::TICK, 14.0).color(Color::srgb(a))))
}

/// What's kept here for the cards: what each message is, the maps, and the letters.
pub type Hats = HashMap<i64, Option<Hat>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cities_numbers_and_codes_are_read() {
        assert_eq!(city("Shipping address\nAlex Morgan\n12 W Main St\nMesa, AZ 85201\nUnited States").as_deref(), Some("Mesa, AZ"));
        assert_eq!(city("From us, 1 Dock Rd, Reno, NV 89501\nShip to: Alex Morgan 400 E Oak Ave Apt 2, SANTA FE, NM 87501-1234").as_deref(), Some("Santa Fe, NM"));
        assert!(city("Call us in 10 days or 20 minutes").is_none() && city("").is_none() && city("é AZ 85201").is_some());
        assert_eq!(order_number("Your order (#26122821569312) has shipped!").as_deref(), Some("26122821569312"));
        assert_eq!(order_number("Order number: AB-12345-9").as_deref(), Some("AB-12345-9"));
        assert!(order_number("In order to help you").is_none());
        assert_eq!(promo("Use code SAVE20 at checkout").as_deref(), Some("SAVE20"));
        assert!(promo("use code at checkout").is_none() && promo("zip code 85201").is_none());
        assert_eq!(heads("<h1>Hi</h1><h2>The canyon at <b>dawn</b></h2><h2>What the river left</h2><h2>Unsubscribe here now</h2>"), ["The canyon at dawn", "What the river left"]);
        let page = "<a href='https://pay.citywater.test/b?x=1&amp;y=2'><b>Pay now</b></a><a href='https://evil.test/p'>Pay</a>";
        assert_eq!(link_saying(page, &["pay"], "billing@citywater.test").as_deref(), Some("https://pay.citywater.test/b?x=1&y=2"));
        assert!(link_saying("<a href='https://evil.test/p'>Pay now</a>", &["pay"], "billing@citywater.test").is_none());
    }

    #[test]
    fn letters_are_told_from_what_came_with_them() {
        let d = "A".repeat(500);
        let e = "B".repeat(500);
        let page = format!("<img id=\"mailpiece-image-src-id\" src=\"data:image/jpeg;base64,{d}\" alt=x><IMG id='campaign-representative-image-src-id' src='data:image/jpeg;base64,{e}'><img id=\"campaign-ridealong-image-src-id\" src=\"data:image/jpeg;base64,{}\"><img id=\"mailpiece-image-src-id\" src=\"cid:x\"><img", "C".repeat(500));
        assert_eq!(pieces(&page), [d.as_str(), e.as_str()]);
    }
}
