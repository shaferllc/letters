//! Help, from HELP.md: every feature by area, a box to find one, and a way to open what it's about.

use std::collections::HashSet;

use rune::{Align, El, Span, TextEdit, Tx, col, el, icon, rich, row, text, text_input};

use crate::app::{App, Page};
use crate::pages::{button, soft, words};
use crate::theme::{Theme, font, icons, leaded};

/// A page that's packed in the app, opened the first time it's read.
#[macro_export]
macro_rules! page {
    ($name:literal) => {{
        static OPEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        OPEN.get_or_init(|| String::from_utf8(miniz_oxide::inflate::decompress_to_vec(include_bytes!(concat!(env!("OUT_DIR"), "/", $name))).unwrap_or_default()).unwrap_or_default()).as_str()
    }};
}

pub fn file() -> &'static str {
    page!("HELP.md")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Topic {
    pub name: String,
    pub lines: Vec<Line>,
    /// What the button says, and the command it gives.
    pub open: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Words(String),
    Item(String),
    /// Something to copy as it is.
    Code(String),
}

impl Line {
    fn said(&self) -> &str {
        match self {
            Self::Words(s) | Self::Item(s) | Self::Code(s) => s,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub name: String,
    pub topics: Vec<Topic>,
}

/// The areas in the file, with what's in each.
pub fn areas(file: &str) -> Vec<Area> {
    let mut out: Vec<Area> = Vec::new();
    for l in file.lines() {
        if let Some(name) = l.strip_prefix("## ") {
            out.push(Area { name: name.trim().into(), topics: Vec::new() });
            continue;
        }
        let Some(area) = out.last_mut() else { continue };
        if let Some(name) = l.strip_prefix("### ") {
            area.topics.push(Topic { name: name.trim().into(), ..Topic::default() });
            continue;
        }
        let Some(t) = area.topics.last_mut().filter(|_| !l.trim().is_empty()) else { continue };
        if let Some((name, id)) = l.strip_prefix('[').and_then(|l| l.strip_suffix(')')).and_then(|l| l.split_once("](")) {
            t.open = Some((name.into(), id.into()));
        } else if let Some(code) = l.strip_prefix("    ") {
            t.lines.push(Line::Code(code.trim().into()));
        } else if let Some(item) = l.strip_prefix("- ") {
            t.lines.push(Line::Item(item.trim().into()));
        } else {
            t.lines.push(Line::Words(l.trim().into()));
        }
    }
    out
}

/// Words with `**these**` made bold, and where the bold ones are.
fn marked(s: &str) -> (String, Vec<Span>) {
    let (mut out, mut spans) = (String::new(), Vec::new());
    for (i, part) in s.split("**").enumerate() {
        let from = out.len();
        out += part;
        if i % 2 == 1 {
            spans.push(Span::new(from, out.len()).bold());
        }
    }
    (out, spans)
}

/// What's looked for and what it's looked for in, made alike: a curly apostrophe is hard to type.
fn plain(s: &str) -> String {
    s.to_lowercase().replace('’', "'").replace("**", "")
}

/// Whether there's a topic of this name.
#[cfg(test)]
pub fn has_topic(name: &str) -> bool {
    areas(file()).iter().flat_map(|a| &a.topics).any(|t| t.name == name)
}

#[derive(Default)]
pub struct Help {
    pub areas: Vec<Area>,
    pub find: TextEdit,
    /// The areas that aren't as they start, and the topics opened. Only the first area starts open.
    turned: HashSet<String>,
    pub open: HashSet<String>,
}

impl Help {
    /// The topics every typed word is in, with their areas. Those named for it come first.
    pub fn found(&self) -> Vec<(&str, &Topic)> {
        let typed = plain(&self.find.text);
        let typed: Vec<&str> = typed.split_whitespace().collect();
        let has = |all: &str| typed.iter().all(|w| all.contains(w));
        let mut out: Vec<(bool, &str, &Topic)> = self.areas.iter().flat_map(|a| a.topics.iter().map(move |t| (a.name.as_str(), t))).filter_map(|(a, t)| {
            let name = plain(&t.name);
            let said = t.lines.iter().map(|l| plain(l.said())).collect::<Vec<_>>().join("\n");
            has(&format!("{a}\n{name}\n{said}").to_lowercase()).then(|| (has(&name), a, t))
        }).collect();
        out.sort_by_key(|(named, ..)| !named);
        out.into_iter().map(|(_, a, t)| (a, t)).collect()
    }
}

impl App {
    pub fn open_help(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Help, tx);
        self.stop_pointing();
        let file: Vec<&str> = file().lines().filter(|l| self.here.covers(l)).collect();
        let mut areas = areas(&file.join("\n"));
        // One about nothing that's here has nothing left in it.
        areas.iter_mut().for_each(|a| a.topics.retain(|t| !t.lines.is_empty() && (self.here.claude || t.name != "Open an alert in Claude Code")));
        self.help = Help { areas, ..Help::default() };
        self.read_tours();
        self.offer_tour();
        if self.settings_open {
            tx.focus_window("main");
        }
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// Opens Help at one topic.
    pub fn open_topic(&mut self, name: &str, tx: &mut Tx) {
        self.open_help(tx);
        self.help.find = TextEdit::new(name);
    }

    /// Opens what a topic is about.
    fn show_from_help(&mut self, id: &str, tx: &mut Tx) {
        // The search box is over the list, which Help covers.
        if id == "search" {
            self.choose(None, tx);
        }
        self.command(id, tx);
    }
}

/// Topics on one card, with rules between them that start where their names do.
fn card(t: &Theme, hair: f32, lines: Vec<El>) -> El {
    let last = lines.len().saturating_sub(1);
    col().w_full().clip_rounded(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).children(lines.into_iter().enumerate().map(|(i, l)| {
        col().w_full().child(l).children((i < last).then(|| row().w_full().px(16.0).child(el().grow(1.0).h(hair).fill(t.edge))))
    }))
}

fn topic(t: &Theme, i: String, area: Option<&str>, topic: &Topic, open: bool) -> El {
    let name = topic.name.clone();
    let head = row().key(format!("topic-{i}")).role("button").expanded(open).label(name.clone()).focusable(true)
        .w_full().px(16.0).py(10.0).gap(12.0).items_center().hover(t.hover)
        .child(text(name.clone()).font(leaded(13.5, if open { 650.0 } else { 500.0 }, 20.0)).color(t.text).wrap().grow(1.0).min_w(0.0))
        .children(area.map(|a| text(a.to_string()).font(font(12.5, 400.0)).color(t.soft)))
        .child(icon(if open { &icons::DOWN } else { &icons::CHEVRON }, 13.0).color(t.faint))
        .on_press(move |s: &mut App, _: &mut Tx| {
            if !s.help.open.remove(&name) {
                s.help.open.insert(name.clone());
            }
        });
    if !open {
        return head;
    }
    let said = |s: &str| {
        let (words, spans) = marked(s);
        rich(words, spans).font(leaded(13.5, 400.0, 20.5)).color(t.text).wrap().selectable(true)
    };
    let lines = topic.lines.iter().map(|l| match l {
        Line::Words(s) => said(s).w_full(),
        Line::Item(s) => row().w_full().gap(9.0).child(text("•").font(leaded(13.5, 400.0, 20.5)).color(t.accent)).child(said(s).grow(1.0).min_w(0.0)),
        Line::Code(s) => {
            let code = s.clone();
            row().w_full().px(12.0).py(9.0).gap(12.0).items_center().radius(8.0).fill(t.field)
                .child(text(s.clone()).font(leaded(12.0, 400.0, 18.0).mono()).color(t.text).wrap_anywhere().selectable(true).grow(1.0).min_w(0.0))
                .child(button(t, &format!("copy-{i}"), "Copy", false).on_press(move |s: &mut App, tx: &mut Tx| {
                    tx.copy(&code);
                    s.say("Copied");
                }))
        }
    });
    let show = topic.open.clone().map(|(name, id)| {
        row().mt(4.0).child(button(t, &format!("show-{i}"), &name, false).on_press(move |s: &mut App, tx: &mut Tx| s.show_from_help(&id, tx)))
    });
    col().w_full().child(head).child(col().w_full().px(16.0).pb(15.0).gap(7.0).children(lines).children(show))
}

pub fn page(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> El {
    let h = &app.help;
    let typed = !h.find.text.trim().is_empty();
    let mut body = col().w_full().gap(8.0)
        .child(text("Help").font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, "How Letters works", 21.0, 700.0))
        .child(row().w_full().h(40.0).mt(4.0).px(13.0).gap(9.0).items_center().radius(10.0).fill(t.field)
            .child(icon(&icons::SEARCH, 17.0).color(t.soft))
            .child(text_input(&h.find, font(14.5, 400.0)).key("help-find").label("Find a topic").placeholder("What do you want to do?", t.faint)
                .on_edit(|s: &mut App| &mut s.help.find).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().grow(1.0).h_full())
            .children(typed.then(|| el().key("help-clear").role("button").label("Clear search").focusable(true).size(22.0, 22.0).center().radius(11.0).hover(t.hover)
                .child(icon(&icons::CLOSE, 13.0).color(t.soft)).on_press(|s: &mut App| s.help.find.clear()))));
    if typed {
        let found = h.found();
        if found.is_empty() {
            body = body.child(col().w_full().items_center().pt(40.0).child(text("Nothing in Help says that. Try one word").key("help-none").font(font(14.0, 400.0)).color(t.soft)));
        } else {
            // With only a few, there's nothing to choose between.
            let few = found.len() <= 2;
            body = body.child(soft(t, crate::app::plural(found.len(), "topic")).mt(4.0))
                .child(card(t, hair, found.iter().enumerate().map(|(i, (a, x))| topic(t, format!("found-{i}"), Some(a), x, few != h.open.contains(&x.name))).collect()));
        }
        return crate::home::wide(t, kit, "page", body, 760.0);
    }
    body = body.children(crate::tour::offer(app, t).map(|o| o.mt(6.0))).child(crate::tour::list(app, t, hair));
    for (i, a) in h.areas.iter().enumerate() {
        let open = (i == 0) != h.turned.contains(&a.name);
        let name = a.name.clone();
        body = body.child(
            row().key(format!("area-{i}")).role("button").expanded(open).label(a.name.clone()).focusable(true)
                .w_full().h(38.0).mt(if i == 0 { 10.0 } else { 6.0 }).px(8.0).gap(10.0).items_center().radius(8.0).hover(t.hover)
                .child(icon(if open { &icons::DOWN } else { &icons::CHEVRON }, 14.0).color(t.soft))
                .child(text(a.name.clone()).font(font(14.0, 700.0)).color(t.text).grow(1.0))
                .on_press(move |s: &mut App, _: &mut Tx| {
                    if !s.help.turned.remove(&name) {
                        s.help.turned.insert(name.clone());
                    }
                }),
        );
        if open {
            body = body.child(card(t, hair, a.topics.iter().enumerate().map(|(k, x)| topic(t, format!("{i}-{k}"), None, x, h.open.contains(&x.name))).collect()));
        }
    }
    crate::home::wide(t, kit, "page", body, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(name: &str) -> String {
        let all = areas(file());
        let t = all.iter().flat_map(|a| &a.topics).find(|t| t.name == name).unwrap_or_else(|| panic!("{name}"));
        t.lines.iter().map(|l| l.said().replace("**", "")).collect::<Vec<_>>().join("\n")
    }

    /// The names in some code that follow `start` and a first word in quotes.
    fn named(code: &str, start: &str) -> Vec<String> {
        code.split(start).skip(1).filter_map(|l| l.split('"').nth(2).map(Into::into)).collect()
    }

    #[test]
    fn the_file_reads_and_every_topic_is_whole() {
        let all = areas(file());
        assert!(all.len() >= 10 && all.iter().all(|a| !a.topics.is_empty()));
        let topics: Vec<&Topic> = all.iter().flat_map(|a| &a.topics).collect();
        let names: HashSet<&str> = topics.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names.len(), topics.len(), "topics are opened by name");
        for t in topics {
            assert!(!t.lines.is_empty(), "{}", t.name);
            for l in &t.lines {
                assert!(l.said().matches("**").count() % 2 == 0 && !l.said().contains(['\\', '`']), "{}: {}", t.name, l.said());
                assert!(!l.said().contains('\'') && !l.said().contains("]("), "{}: {}", t.name, l.said());
            }
        }
        assert_eq!(marked("a **b** c").0, "a b c");
    }

    #[test]
    fn buttons_open_things_and_never_act() {
        // Anything that archives, sends, asks Claude or changes a setting has no place on a button here.
        const OPENS: [&str; 51] = [
            "find-time", "seek-event", "quit",
            "feeds",
            "privacy", "company-addresses",
            "links",
            "folders", "breaches", "settings-accounts",            "dev", "dev-mail", "dev-terminal", "tune",
            "inbox", "tutorials", "add-account", "tab-people", "tab-invites", "tab-all", "files", "activity", "pass", "snoozed", "search", "write", "drafts", "jot", "today", "subs", "gate", "junk",
            "suspects", "new-rule", "new-list", "ai", "news", "keys", "rules", "live", "issue", "clips", "settings", "week", "room", "pins", "folk", "projects", "agenda", "trips", "money",
        ];
        let app = include_str!("app.rs");
        let handled = app.split("pub fn command(").nth(1).unwrap().split("pub fn set_background").next().unwrap();
        for t in areas(file()).iter().flat_map(|a| &a.topics) {
            let Some((name, id)) = &t.open else { continue };
            assert!(name == "Show Me" || name == "Try It", "{name}");
            if let Some(p) = id.strip_prefix("settings-") {
                assert!(crate::settings::pane_of(p).is_some(), "{id}");
                continue;
            }
            assert!(OPENS.contains(&id.as_str()), "{id} on {}", t.name);
            assert!(handled.contains(&format!("\"{id}\"")), "{id} isn’t a command");
        }
    }

    #[test]
    fn everything_there_is_is_in_help() {
        let commands = said("Everything ⌘K can do");
        for (name, _) in crate::bar::COMMANDS {
            assert!(commands.contains(name), "{name} is in ⌘K and not in Help");
        }
        let keys = said("Keys, one by one");
        for (what, key) in crate::settings::KEYS {
            // One line there is about pointing, and has no key.
            let start = if key.starts_with("These") { what } else { key };
            assert!(keys.lines().any(|l| l.starts_with(&format!("{start}: "))), "{key} ({what}) is in Shortcuts and not in Help");
        }
        let menus = said("What’s in the menus");
        for name in named(include_str!("lib.rs"), "        item!(\"").into_iter().filter(|n| !n.starts_with('$')) {
            assert!(menus.contains(&name), "{name} is in a menu and not in Help");
        }
        let all = plain(file());
        let code = include_str!("settings.rs");
        for name in named(code, "self.flips(\"").into_iter().chain(named(code, "self.choose(\"")) {
            assert!(all.contains(&plain(&name)), "{name} is in Settings and not in Help");
        }
    }

    #[test]
    fn topics_are_found_by_any_of_their_words() {
        let mut h = Help { areas: areas(file()), ..Help::default() };
        h.find = TextEdit::new("snooze");
        assert_eq!(h.found()[0].1.name, "Snooze", "the one named for it is first");
        h.find = TextEdit::new("what's app-specific apple");
        assert!(h.found().is_empty() || h.found().len() < 5);
        h.find = TextEdit::new("app-specific password");
        assert!(h.found().iter().any(|(_, t)| t.name.starts_with("iCloud")));
        h.find = TextEdit::new("zebra");
        assert!(h.found().is_empty());
    }
}
