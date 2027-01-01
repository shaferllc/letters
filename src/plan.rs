//! Projects: conversations that belong together, each at its own step, with their files, people and
//! dates. And who's in a conversation, who joined and who was left off.

use rune::{El, PopupItem, PopupMenu, TextEdit, Tx, col, icon, row, text, text_input};
use rune_kit::Kit;
use serde::{Deserialize, Serialize};

use crate::app::{App, Letter, Page, now, plural};
use crate::home::wide;
use crate::pages::{button, group, opens, soft, title};
use crate::shelf::Filed;
use crate::store::Mail;
use crate::theme::{Theme, font, icons};

const DAY: i64 = 86_400;
/// An answer that's taken this long is worth asking after.
const SLOW: i64 = 5 * DAY;
/// The kinds of project, with the steps a conversation goes through in each. The last one is the end.
pub const KINDS: [(&str, &str, &[&str]); 3] = [
    ("work", "Work", &["To Do", "Waiting", "Done"]),
    ("quotes", "Quotes", &["Asked", "Quoted", "Deciding", "Settled"]),
    ("jobs", "Job Talks", &["Applied", "Talking", "Interview", "Offer", "Closed"]),
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub steps: Vec<String>,
    /// Conversations, with the step each is at.
    pub talks: Vec<(i64, usize)>,
}

/// A conversation in a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Talk {
    pub newest: Mail,
    pub step: usize,
    /// Whether the last word was yours.
    pub yours: bool,
}

/// What's in the project being shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub talks: Vec<Talk>,
    pub files: Vec<Filed>,
    pub people: Vec<(String, String)>,
    pub events: Vec<(i64, String, i64)>,
}

#[derive(Default)]
pub struct Plans {
    pub all: Vec<Project>,
    pub open: usize,
    pub naming: TextEdit,
    pub shown: Shown,
}

/// Who a conversation is between, in the order they came.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Circle {
    pub here: Vec<String>,
    /// Those who weren't on the first message, and when they came.
    pub joined: Vec<(String, i64)>,
    /// Those who aren't on the newest message any more, and the last one they were on.
    pub left: Vec<(String, i64)>,
}

/// Works out who's in a conversation from who each message was between, the oldest first.
pub fn who_is_in(said: &[(i64, Vec<String>)]) -> Circle {
    let mut seen: Vec<(String, i64, i64)> = Vec::new();
    for (at, who) in said {
        for w in who {
            match seen.iter_mut().find(|(a, ..)| a == w) {
                Some(s) => s.2 = *at,
                None => seen.push((w.clone(), *at, *at)),
            }
        }
    }
    let (Some((first, _)), Some((last, now))) = (said.first(), said.last()) else { return Circle::default() };
    let mut c = Circle::default();
    for (w, came, went) in seen {
        if now.contains(&w) {
            if came > *first {
                c.joined.push((w.clone(), came));
            }
            c.here.push(w);
        } else if went < *last {
            c.left.push((w, went));
        }
    }
    c
}

fn day(at: i64) -> String {
    let d = rune::LocalTime::at(at * 1000);
    format!("{} {}", crate::ui::month(d.month), d.day)
}

fn between(l: &Letter) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in std::iter::once(&l.mail.address).chain(&l.extra.to).chain(&l.extra.cc) {
        let a = a.to_lowercase();
        if a.contains('@') && !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

impl App {
    pub fn read_projects(&mut self) {
        self.plans.all = self.store.setting("projects").and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default();
    }

    fn keep_projects(&mut self) {
        self.store.set_setting("projects", &serde_json::to_string(&self.plans.all).unwrap_or_default()).ok();
        self.read_project();
    }

    pub fn open_projects(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Plans, tx);
        self.stop_pointing();
        self.read_project();
    }

    pub fn read_project(&mut self) {
        self.plans.open = self.plans.open.min(self.plans.all.len().saturating_sub(1));
        let Some(p) = self.plans.all.get(self.plans.open) else { return self.plans.shown = Shown::default() };
        let mut out = Shown::default();
        let threads: Vec<i64> = p.talks.iter().map(|(t, _)| *t).collect();
        let now = now();
        for m in self.store.threads(&threads).unwrap_or_default() {
            let mine = self.is_mine(&m.account, &m.address);
            if !mine && out.people.iter().all(|(a, _)| *a != m.address) {
                out.people.push((m.address.clone(), m.name.clone()));
            }
            let names = self.store.body(m.id).ok().flatten().map(|(_, n)| n).unwrap_or_default();
            out.files.extend(names.into_iter().filter(|n| crate::shelf::is_worth(n, m.bulk)).map(|name| Filed {
                id: m.id, name, who: m.name.clone(), address: m.address.clone(), subject: m.subject.clone(), received: m.received,
            }));
            if let Some(e) = self.store.extra(m.id).event.filter(|e| !e.cancelled)
                && let Some(at) = e.starts.as_ref().map(crate::event::Time::moment).filter(|at| *at > now)
                && out.events.iter().all(|(_, n, _)| *n != e.title)
            {
                out.events.push((m.id, e.title.clone(), at));
            }
            if out.talks.iter().all(|t| t.newest.thread != m.thread) {
                let step = p.talks.iter().find(|(t, _)| *t == m.thread).map_or(0, |(_, s)| *s).min(p.steps.len().saturating_sub(1));
                out.talks.push(Talk { newest: m, step, yours: mine });
            }
        }
        out.events.sort_by_key(|e| e.2);
        self.plans.shown = out;
    }

    pub fn new_project(&mut self, kind: &str) {
        let name = self.plans.naming.text.trim().to_string();
        if name.is_empty() {
            return self.say("Give the project a name first");
        }
        if self.plans.all.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
            return self.say(&format!("There’s a project called {name} already"));
        }
        let steps = KINDS.iter().find(|(k, ..)| *k == kind).unwrap_or(&KINDS[0]).2;
        self.plans.all.push(Project { name, steps: steps.iter().map(ToString::to_string).collect(), talks: Vec::new() });
        self.plans.open = self.plans.all.len() - 1;
        self.plans.naming = TextEdit::new("");
        self.keep_projects();
    }

    /// Puts conversations in a project, at its first step.
    pub fn to_project(&mut self, i: usize, threads: &[i64]) {
        let Some(p) = self.plans.all.get_mut(i) else { return };
        let had = p.talks.len();
        for t in threads {
            if p.talks.iter().all(|(x, _)| x != t) {
                p.talks.push((*t, 0));
            }
        }
        let (added, name) = (p.talks.len() - had, p.name.clone());
        self.keep_projects();
        self.say(&if added == 0 { format!("It’s in {name} already") } else { format!("Added to {name}") });
    }

    pub fn step_to(&mut self, thread: i64, step: Option<usize>) {
        let Some(p) = self.plans.all.get_mut(self.plans.open) else { return };
        match step {
            Some(n) if n < p.steps.len() => p.talks.iter_mut().filter(|(t, _)| *t == thread).for_each(|t| t.1 = n),
            Some(_) => {}
            None => p.talks.retain(|(t, _)| *t != thread),
        }
        self.keep_projects();
    }

    pub fn drop_project(&mut self) {
        if self.plans.open < self.plans.all.len() {
            let p = self.plans.all.remove(self.plans.open);
            self.keep_projects();
            self.say(&format!("Removed the project {}. Its mail stays where it is", p.name));
        }
    }

    /// The projects to choose from for some conversations.
    pub fn project_menu(&self) -> PopupMenu {
        let all = self.plans.all.iter().enumerate().fold(PopupMenu::new(), |m, (i, p)| m.item(PopupItem::new(format!("to-project {i}"), p.name.clone())));
        let all = if self.plans.all.is_empty() { all } else { all.separator() };
        all.item(PopupItem::new("to-project new", "New Project…"))
    }

    /// Does what was picked there.
    pub fn picked_project(&mut self, picked: &str, threads: &[i64], tx: &mut Tx) {
        match picked.strip_prefix("to-project ") {
            Some("new") => {
                self.open_projects(tx);
                tx.focus("project-name", false);
                self.say("Name the project first. Then add conversations to it");
            }
            Some(i) => if let Ok(i) = i.parse() { self.to_project(i, threads) },
            None => {}
        }
    }
}

/// Who's in the open conversation, when that has changed or there are several.
pub fn circle(app: &App, t: &Theme, shown: &[Letter]) -> Option<El> {
    let m = &shown.last()?.mail;
    if shown.len() < 2 || m.bulk {
        return None;
    }
    let said: Vec<(i64, Vec<String>)> = // One that's only to yourself, or doesn't say who it was to, says nothing about who was left off.
        shown.iter().map(|l| (l.mail.received, between(l).into_iter().filter(|a| !app.is_mine(&m.account, a)).collect::<Vec<_>>())).filter(|(_, who)| !who.is_empty()).collect();
    let c = who_is_in(&said);
    if c.left.is_empty() && c.joined.is_empty() && c.here.len() < 3 {
        return None;
    }
    let chip = |i: String, address: &str, about: String, off: bool| {
        let (name, who) = (app.called(address), address.to_string());
        row().key(i).role("button").label(format!("{name}{about}. Everything with them")).help(address.to_string()).focusable(true)
            .h(26.0).pl(3.0).pr(9.0).gap(6.0).items_center().radius(13.0).fill(t.field).hover(t.hover)
            .child(crate::ui::avatar(app, address, &name, false, 20.0))
            .child(text(format!("{name}{about}")).font(font(12.5, 500.0)).color(if off { t.soft } else { t.text }).truncate())
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_person(&who, tx))
    };
    let mut out = row().key("circle").w_full().mt(12.0).gap(6.0).flex_wrap().items_center();
    for (i, a) in c.here.iter().take(12).enumerate() {
        let came = c.joined.iter().find(|(w, _)| w == a).map_or(String::new(), |(_, at)| format!(" · joined {}", day(*at)));
        out = out.child(chip(format!("in-{i}"), a, came, false));
    }
    if c.here.len() > 12 {
        out = out.child(text(format!("and {} more", c.here.len() - 12)).font(font(12.5, 400.0)).color(t.soft));
    }
    for (i, (a, at)) in c.left.iter().take(8).enumerate() {
        out = out.child(chip(format!("off-{i}"), a, format!(" · left off after {}", day(*at)), true));
    }
    Some(out)
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let p = &app.plans;
    let mut body = col().w_full().gap(10.0).child(crate::hero::top(app, crate::hero::Scene::Plans, "Projects", match p.all.len() { 0 => "Start a project".to_string(), n => plural(n, "project") }))
        .child(row().w_full().gap(8.0).items_center()
            .child(row().grow(1.0).h(34.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&p.naming, font(14.0, 400.0)).key("project-name").label("Name of a new project").placeholder("Kitchen quotes, a new job, a client’s site", t.faint)
                .on_edit(|s: &mut App| &mut s.plans.naming).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, _: &mut Tx| s.new_project("work"))))
            .child(button(t, "project-add", "Add Project…", true).on_press(|_: &mut App, tx: &mut Tx| {
                let menu = KINDS.iter().fold(PopupMenu::new(), |m, (k, name, steps)| m.item(PopupItem::new(*k, format!("{name}: {}", steps.join(", ")))));
                tx.popup_menu(menu, "project-add", |s: &mut App, picked, _| if let Some(k) = picked { s.new_project(k) });
            })));
    if p.all.is_empty() {
        body = body.child(soft(t, "A project keeps conversations, their files, people and dates in one place, and shows how far along each one is. Name one, then right-click a conversation and choose Keep, Add to Project."));
        return wide(t, kit, "page", body, 760.0);
    }
    if p.all.len() > 1 {
        body = body.child(crate::pages::tabs(t, p.all.iter().enumerate().map(|(i, x)| {
            crate::pages::tab(t, &format!("project-{i}"), &x.name, i == p.open).on_press(move |s: &mut App| {
                s.plans.open = i;
                s.read_project();
            })
        }).collect()));
    }
    let Some(open) = p.all.get(p.open) else { return wide(t, kit, "page", body, 760.0) };
    body = body.child(row().w_full().mt(12.0).gap(10.0).items_center()
        .child(text(open.name.clone()).font(font(17.0, 700.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
        .child(text(plural(p.shown.talks.len(), "conversation")).font(font(12.5, 400.0)).color(t.soft))
        .child(button(t, "project-drop", "Remove…", false).on_press(|_: &mut App, tx: &mut Tx| {
            tx.popup_menu(PopupMenu::new().item(PopupItem::new("yes", "Remove This Project, and Keep Its Mail")), "project-drop", |s: &mut App, picked, _| if picked.is_some() { s.drop_project() });
        })));
    if p.shown.talks.is_empty() {
        body = body.child(soft(t, "Nothing in it yet. Right-click a conversation and choose Keep, Add to Project."));
    }
    let now = now();
    let end = open.steps.len().saturating_sub(1);
    for (n, step) in open.steps.iter().enumerate() {
        let here: Vec<&Talk> = p.shown.talks.iter().filter(|x| x.step == n).collect();
        if here.is_empty() {
            continue;
        }
        body = body.child(title(t, if n == end { &icons::TICK } else { &icons::LETTER }, step).child(text(here.len().to_string()).font(font(12.5, 400.0)).color(t.soft)))
            .child(group(t, hair, here.into_iter().map(|k| {
                let (m, thread) = (&k.newest, k.newest.thread);
                let subject = app.called.get(&thread).cloned().unwrap_or_else(|| if m.subject.is_empty() { "No subject".into() } else { m.subject.clone() });
                let ago = now - m.received;
                let days = match ago / DAY { 0 => "today".to_string(), d => format!("{} ago", plural(d as usize, "day")) };
                let slow = k.yours && n != end && ago > SLOW;
                let turn = if n == end { days } else if k.yours { format!("Waiting for an answer, sent {days}") } else { format!("Your turn, they wrote {days}") };
                let (at, steps) = (format!("step-{thread:x}"), open.steps.clone());
                row().key(format!("in-project-{thread:x}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                    .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 30.0))
                    .child(col().key(format!("open-talk-{thread:x}")).role("button").label(format!("Open: {subject}")).focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                        .child(text(subject.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                        .child(text(turn).font(font(12.5, if slow { 600.0 } else { 400.0 })).color(if slow { t.danger } else { t.soft }).truncate().w_full())
                        .on_press(move |s: &mut App, tx: &mut Tx| s.show(thread, tx)))
                    .child(button(t, &at, "Move…", false).help("Move it to another step, or take it out").on_press({
                        let at = at.clone();
                        move |_: &mut App, tx: &mut Tx| {
                            let menu = steps.iter().enumerate().fold(PopupMenu::new(), |m, (i, x)| m.item(PopupItem::new(i.to_string(), x.clone()).checked(i == n)));
                            tx.popup_menu(menu.separator().item(PopupItem::new("out", "Take Out of the Project")), at.as_str(), move |s: &mut App, picked, _| match picked {
                                Some("out") => s.step_to(thread, None),
                                Some(i) => if let Ok(i) = i.parse() { s.step_to(thread, Some(i)) },
                                None => {}
                            });
                        }
                    }))
            }).collect()));
    }
    let s = &p.shown;
    if !s.events.is_empty() {
        body = body.child(title(t, &icons::CALENDAR, "Dates")).child(group(t, hair, s.events.iter().enumerate().map(|(i, (id, name, at))| {
            opens(t, row().key(format!("project-event-{i}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
                .child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(crate::ui::moment(*at)).font(font(12.5, 500.0)).color(t.soft)), *id, name.clone())
        }).collect()));
    }
    if !s.people.is_empty() {
        body = body.child(title(t, &icons::PEOPLE, "People")).child(row().w_full().gap(8.0).flex_wrap().children(s.people.iter().take(24).enumerate().map(|(i, (a, name))| {
            let who = a.clone();
            row().key(format!("project-who-{i}")).role("button").label(format!("Everything with {name}")).help(a.clone()).focusable(true).h(32.0).pl(4.0).pr(12.0).gap(8.0).items_center().radius(16.0).fill(t.field).hover(t.hover)
                .child(crate::ui::avatar(app, a, name, false, 24.0))
                .child(text(name.clone()).font(font(13.0, 500.0)).color(t.text).truncate())
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_person(&who, tx))
        })));
    }
    if !s.files.is_empty() {
        body = body.child(title(t, &icons::CLIP, "Files")).child(group(t, hair, s.files.iter().take(40).enumerate().map(|(i, f)| {
            let (id, open, runs) = (f.id, f.name.clone(), crate::files::runs(&f.name));
            row().key(format!("project-file-{i}")).role("button").label(f.name.clone()).focusable(true).w_full().px(14.0).py(10.0).gap(14.0).items_center().hover(t.hover).press(t.press)
                .child(icon(&icons::CLIP, 17.0).color(t.accent))
                .child(text(f.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(f.who.clone()).font(font(12.5, 400.0)).color(t.soft))
                .on_press(move |s: &mut App| s.fetch_files(id, if runs { crate::files::Want::Save(open.clone()) } else { crate::files::Want::Open(open.clone()) }))
        }).collect()));
    }
    wide(t, kit, "page", body, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_joined_and_who_was_left_off() {
        let say = |at: i64, who: &str| (at, who.split(' ').map(String::from).collect::<Vec<_>>());
        let c = who_is_in(&[say(1, "ann bo cy"), say(2, "bo ann cy"), say(3, "ann bo di")]);
        assert_eq!(c, Circle { here: vec!["ann".into(), "bo".into(), "di".into()], joined: vec![("di".into(), 3)], left: vec![("cy".into(), 2)] });
        assert_eq!(who_is_in(&[]), Circle::default());
        assert!(who_is_in(&[say(1, "ann")]).joined.is_empty());
    }
}
