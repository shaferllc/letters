//! The road to 1.0, from ROADMAP.md: what's done, what's next, and what's left to mark off.

use std::collections::HashMap;

use rune::{El, PointerPress, PopupItem, PopupMenu, Tx, col, el, icon, row, text};

use crate::app::{App, Page};
use crate::pages::{button, group, words};
use crate::theme::{Theme, font, icons, leaded};

const FILE: &str = include_str!("../ROADMAP.md");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    pub name: String,
    /// What there is to do, and whether the file says it's done.
    pub items: Vec<(String, bool)>,
}

/// The stages that have something to mark off.
pub fn stages(file: &str) -> Vec<Stage> {
    let mut out: Vec<Stage> = Vec::new();
    for l in file.lines() {
        if let Some(name) = l.strip_prefix("## ") {
            out.push(Stage { name: name.trim().into(), items: Vec::new() });
        } else if let (Some(what), Some(s)) = (l.strip_prefix("- [").and_then(|l| l.split_once("] ")), out.last_mut()) {
            s.items.push((what.1.trim().into(), what.0 == "x"));
        }
    }
    out.retain(|s| !s.items.is_empty());
    out
}

#[derive(Default)]
pub struct Road {
    pub stages: Vec<Stage>,
    /// What someone marked or unmarked here, which is later than what the file says.
    marks: HashMap<String, bool>,
    /// What someone wants done next.
    wanted: Option<String>,
    /// The stages opened or shut by hand.
    turned: HashMap<String, bool>,
}

impl Road {
    pub fn is_done(&self, what: &str) -> bool {
        let filed = || self.stages.iter().flat_map(|s| &s.items).any(|(w, d)| w == what && *d);
        self.marks.get(what).copied().unwrap_or_else(filed)
    }

    /// What's next: what someone asked for, or the first thing that isn't done.
    pub fn next(&self) -> Option<(&str, &str)> {
        let left = || self.stages.iter().flat_map(|s| s.items.iter().map(move |(w, _)| (s.name.as_str(), w.as_str()))).filter(|(_, w)| !self.is_done(w));
        self.wanted.as_deref().and_then(|n| left().find(|(_, w)| *w == n)).or_else(|| left().next())
    }

    fn count(&self, s: &Stage) -> usize {
        s.items.iter().filter(|(w, _)| self.is_done(w)).count()
    }
}

impl App {
    pub fn open_road(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Road, tx);
        self.road.stages = stages(FILE);
        self.road.marks = self.store.setting("road").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        self.road.wanted = self.store.setting("road next").filter(|s| !s.is_empty());
    }

    pub fn mark_road(&mut self, what: &str) {
        let done = !self.road.is_done(what);
        self.road.marks.insert(what.into(), done);
        self.store.set_setting("road", &serde_json::to_string(&self.road.marks).unwrap_or_default()).ok();
    }

    pub fn want_next(&mut self, what: &str) {
        self.road.wanted = Some(what.into());
        self.store.set_setting("road next", what).ok();
    }
}

/// A bar that fills as things are marked off.
fn bar(t: &Theme, key: &str, done: usize, all: usize, h: f32) -> El {
    let part = done as f32 / all.max(1) as f32;
    el().key(format!("bar-{key}")).w_full().h(h).radius(h / 2.0).fill(t.field)
        .child(el().key(format!("fill-{key}")).w_frac(part).h_full().radius(h / 2.0).fill(if done == all { t.good } else { t.accent }).motion(rune::Spring::new(0.5, 0.1)))
}

pub fn page(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> El {
    let r = &app.road;
    let (done, all) = r.stages.iter().fold((0, 0), |(d, a), s| (d + r.count(s), a + s.items.len()));
    let mut body = col().w_full().gap(8.0)
        .child(text("Roadmap").font(font(13.0, 600.0)).color(t.soft))
        .child(row().w_full().items_center().gap(12.0)
            .child(words(t, "The road to 1.0", 21.0, 700.0).grow(1.0))
            .child(crate::scene::rolling(done, font(15.0, 700.0), t.accent))
            .child(text(format!("of {all}")).font(font(13.0, 400.0)).color(t.soft)))
        .child(bar(t, "all", done, all, 6.0));
    if let Some((stage, what)) = r.next() {
        let mark = what.to_string();
        body = body.child(
            row().key("road-next").w_full().mt(10.0).px(16.0).py(14.0).gap(14.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.16 } else { 0.09 }))
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(format!("Next up · {stage}")).font(font(12.5, 600.0)).color(t.accent))
                    .child(words(t, what, 15.0, 650.0)))
                .child(button(t, "road-done", "Mark Done", true).on_press(move |s: &mut App, _: &mut Tx| s.mark_road(&mark))),
        );
    }
    let current = r.next().map(|(s, _)| s.to_string());
    for (i, s) in r.stages.iter().enumerate() {
        let n = r.count(s);
        let open = r.turned.get(&s.name).copied().unwrap_or(current.as_ref() == Some(&s.name));
        let name = s.name.clone();
        body = body.child(
            row().key(format!("stage-{i}")).role("button").label(format!("{}, {n} of {} done", s.name, s.items.len())).focusable(true)
                .w_full().h(38.0).mt(if i == 0 { 12.0 } else { 0.0 }).px(8.0).gap(10.0).items_center().radius(8.0).hover(t.hover)
                .child(icon(if open { &icons::DOWN } else { &icons::CHEVRON }, 14.0).color(t.soft))
                .child(text(s.name.clone()).font(font(14.0, 700.0)).color(t.text).grow(1.0))
                .child(el().w(90.0).child(bar(t, &format!("stage-{i}"), n, s.items.len(), 4.0)))
                .child(row().w(44.0).justify_end().child(text(format!("{n}/{}", s.items.len())).font(font(12.5, 500.0)).color(if n == s.items.len() { t.good } else { t.soft })))
                .on_press(move |s: &mut App, _: &mut Tx| {
                    s.road.turned.insert(name.clone(), !open);
                }),
        );
        if open {
            body = body.child(group(t, hair, s.items.iter().enumerate().map(|(k, (what, _))| {
                let on = r.is_done(what);
                let (mark, ask) = (what.clone(), what.clone());
                row().key(format!("road-{i}-{k}")).role("checkbox").label(format!("{what}, {}", if on { "done" } else { "to do" })).focusable(true)
                    .w_full().px(16.0).py(10.0).gap(12.0).items_center().hover(t.hover)
                    .child({
                        let b = el().size(20.0, 20.0).radius(6.0).center();
                        if on {
                            b.fill(t.accent).child(icon(&icons::TICK, 14.0).color(t.on_accent).key("tick").transition(rune::Transition::scale(0.3).combined(rune::Transition::opacity()).springs(rune::SpringPair::new(rune::Spring::new(0.3, 0.4), rune::Spring::new(0.12, 0.0)))))
                        } else {
                            b.border(1.5, t.faint)
                        }
                    })
                    .child(text(what.clone()).font(leaded(13.5, 450.0, 20.0)).color(if on { t.soft } else { t.text }).wrap().grow(1.0).min_w(0.0))
                    .on_press(move |s: &mut App, _: &mut Tx| s.mark_road(&mark))
                    .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
                        let ask = ask.clone();
                        tx.popup_menu(PopupMenu::new().item(PopupItem::new("next", "Do This Next")), at, move |s: &mut App, picked, _| {
                            if picked.is_some() {
                                s.want_next(&ask);
                            }
                        });
                    })
            }).collect()));
        }
    }
    crate::home::wide(t, kit, "page", body, 680.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roadmap_reads_and_every_item_is_said_once() {
        let all = stages(FILE);
        assert!(all.len() >= 15 && all[0].name.starts_with("0.27"));
        let mut each: Vec<&String> = all.iter().flat_map(|s| s.items.iter().map(|(w, _)| w)).collect();
        let n = each.len();
        each.sort();
        each.dedup();
        assert_eq!(each.len(), n, "marks are kept by what an item says");
        assert!(!FILE.contains('\\'));
    }
}
