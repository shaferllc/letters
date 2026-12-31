//! Tutorials: a small card over the real app that says one thing to try and notices when it's been
//! done. A tutorial only ever looks. Whatever happens to the mail, the person did it.

use std::collections::HashMap;

use rune::{El, Spring, SpringPair, Transition, Tx, col, el, icon, row, text};

use crate::app::{App, Page, Shelf};
use crate::pages::{button, group, title};
use crate::settings::Pane;
use crate::theme::{Theme, font, icons, leaded};

/// How long a step shows its tick before the next one, in seconds.
const TICKED: f64 = 0.9;

/// One thing to try.
pub struct Step {
    pub what: &'static str,
    /// The key for it, if there's one.
    key: &'static str,
    about: &'static str,
    /// Whether it's been done, going by how things are now and how they were when the step began.
    done: fn(&App, &Before) -> bool,
}

pub struct Tour {
    pub id: &'static str,
    pub name: &'static str,
    about: &'static str,
    pub steps: &'static [Step],
}

impl Tour {
    /// Its steps, without the last of Today's when there's no Claude to ask.
    fn steps(&self, app: &App) -> &'static [Step] {
        if self.id == "today" && !app.here.claude { &self.steps[..self.steps.len() - 1] } else { self.steps }
    }
}

/// How things were when a step began.
#[derive(Clone, Debug, Default)]
pub struct Before {
    open: Option<i64>,
    did: usize,
    decided: usize,
    outbox: usize,
    rules: usize,
    blocked: bool,
    group: String,
    unread: usize,
    pins: usize,
    aside: usize,
}

impl Before {
    fn of(s: &App) -> Self {
        Self {
            open: s.open, did: s.pass.did.len(), decided: s.lists_say.len(), outbox: s.outbox.len(), rules: s.rules.len(), blocked: s.deck.blocked,
            group: s.layout().group.clone(), unread: s.rows.iter().filter(|r| r.unread).count(),
            pins: s.pins.len(), aside: s.in_pile(crate::piles::Pile::Aside),
        }
    }
}

fn in_settings(s: &App, pane: Pane) -> bool {
    (s.settings_open || s.peek) && s.pane == pane
}

fn reads_inbox(s: &App) -> bool {
    s.page == Page::Read && s.shelf == Shelf::Inbox
}

/// Something typed in the message being written.
fn wrote(s: &App, what: fn(&crate::compose::Writing) -> &rune::TextEdit) -> bool {
    s.writing.as_ref().is_some_and(|w| what(w).text.trim().chars().count() > 2)
}

pub const TOURS: [Tour; 9] = [
    Tour { id: "first", name: "The first five minutes", about: "Getting around, and where things are", steps: &[
        Step { what: "Open Today", key: "T", about: "Today is who’s waiting on you, what’s due and what broke. It’s at the top left, and Letters opens on it.", done: |s, _| s.page == Page::Today },
        Step { what: "Go to your inbox", key: "⌘1", about: "People has mail that people wrote. Everything Else, beside it, has what companies and programs send.", done: |s, _| reads_inbox(s) },
        Step { what: "Open a conversation", key: "", about: "Press one in the list. If this tab is empty, try All.", done: |s, _| s.page == Page::Read && s.open.is_some() },
        Step { what: "Go to the next one", key: "J", about: "K goes back up. The arrows work too.", done: |s, b| s.open.is_some() && s.open != b.open },
        Step { what: "Find anything", key: "⌘K", about: "Type part of a command, a name or a question. Esc closes it.", done: |s, _| s.bar.is_some() },
        Step { what: "Come back to Help", key: "?", about: "Every feature is there, with a box to look for one. Nothing you’ve done here changed your mail, except that what you opened is marked read.", done: |s, _| s.bar.is_none() && s.page == Page::Help },
    ] },
    Tour { id: "clear", name: "Clear your inbox", about: "A sender at a time, with one key for each", steps: &[
        Step { what: "Start clearing", key: "P", about: "It begins with whoever has the most mail, and leaves people for last. Nothing moves until you choose.", done: |s, _| s.page == Page::Pass },
        Step { what: "Read the newest", key: "Return", about: "To see what they send before you decide. Return closes it again.", done: |s, _| s.page == Page::Pass && s.pass.peek },
        Step { what: "Choose for one sender", key: "K, E or D", about: "K keeps their mail, E archives it all and D deletes it all. K is the safe one to try.", done: |s, b| s.pass.did.len() > b.did },
        Step { what: "Go back a step", key: "Z", about: "Z puts back what the last choice moved, and asks again.", done: |s, b| s.pass.did.len() < b.did },
        Step { what: "Go on, or stop", key: "Esc", about: "Stop whenever you like. Everything you moved is in Activity, in the Go menu, with an Undo for each.", done: |s, _| s.page != Page::Pass },
    ] },
    Tour { id: "wheel", name: "The wheel and the piles", about: "Do things to mail without aiming, and put it where you’ll find it", steps: &[
        Step { what: "Open the wheel", key: "", about: "Hold the mouse down on a conversation in the list until a circle opens. Or point at one and press W.", done: |s, _| s.wheel.is_some() },
        Step { what: "Pin with it", key: "", about: "Move toward Pin, at the lower right, and let go, or click. If it was pinned already, this unpins it. Esc closes the wheel and does nothing.", done: |s, b| s.pins.len() != b.pins },
        Step { what: "Set one aside", key: "D", about: "Point at a conversation and press D. It leaves the inbox and waits under Set Aside, on the left.", done: |s, b| s.in_pile(crate::piles::Pile::Aside) > b.aside },
        Step { what: "Look at the pile", key: "", about: "Press Set Aside on the left. It’s only there while there’s something in it.", done: |s, _| s.shelf == Shelf::Aside },
        Step { what: "Put it back", key: "D", about: "Point at it and press D again. Q does the same for Reply Later, whose Answer Them All brings up one answer after another.", done: |s, b| s.in_pile(crate::piles::Pile::Aside) < b.aside },
    ] },
    Tour { id: "reading", name: "Read in peace", about: "Newsletters as one issue, clean text, and notes", steps: &[
        Step { what: "Open This Week’s Reading", key: "⌃⌘R", about: "The last seven days of newsletters on one page. If there are none, press Next.", done: |s, _| s.page == Page::Issue },
        Step { what: "Open something as clean text", key: "V", about: "Press a story, or open any message and press V. V again goes back to how it came.", done: |s, _| s.page == Page::Read && s.letters.iter().any(|l| s.reading_in.clean.contains(&l.mail.id)) },
        Step { what: "Start a note", key: "Y", about: "It stays at the top of the conversation, and only you see it.", done: |s, _| s.reading_in.noting.is_some() },
        Step { what: "Save it, or cancel", key: "", about: "To keep a few words from a message instead, select them, right-click and choose Keep This Clip.", done: |s, _| s.reading_in.noting.is_none() },
    ] },
    Tour { id: "gate", name: "Let people in", about: "Who reaches your inbox, and who waits", steps: &[
        Step { what: "Open Who Gets In", key: "", about: "It’s on the left. Mail from anyone who isn’t on your list waits there. Codes, invitations and answers to you come straight in.", done: |s, _| s.page == Page::Gate },
        Step { what: "Decide on someone", key: "← or →", about: "Drag their card, or use the arrows. Right lets them in. Left blocks them and sends their mail to Junk. If no one’s waiting, press Next.", done: |s, b| s.lists_say.len() > b.decided },
        Step { what: "Look at who’s blocked", key: "", about: "Allowed and Blocked are under the cards. Each line can switch lists, and the x takes someone off so they wait again.", done: |s, b| s.deck.blocked != b.blocked },
        Step { what: "Type an address or a place", key: "", about: "In the box beside the lists. A place like shop.com stands for everyone there. Nothing’s added until you press Return or a button.", done: |s, _| s.page == Page::Gate && s.deck.find.text.trim().chars().count() > 2 },
        Step { what: "Choose how strict to be", key: "", about: "Settings, Junk and New Senders, has Who gets in. It can be only people you allow, anyone who’s written before, or everyone.", done: |s, _| in_settings(s, Pane::Junk) },
    ] },
    Tour { id: "write", name: "Write and send", about: "A message to yourself, and calling it back", steps: &[
        Step { what: "Start a message", key: "C", about: "Or press the pencil at the top left.", done: |s, _| s.page == Page::Write && s.writing.is_some() },
        Step { what: "Address it to yourself", key: "", about: "This is a real message, so use your own address. The start of a name is enough for people you’ve had mail with.", done: |s, _| s.writing.as_ref().is_some_and(|w| crate::compose::people(&w.to.text).is_ok_and(|p| !p.is_empty())) },
        Step { what: "Write something", key: "", about: "Give it a subject and a few words. It’s kept in Drafts as you type.", done: |s, _| wrote(s, |w| &w.body) && wrote(s, |w| &w.subject) },
        Step { what: "Make a word bold", key: "⌘B", about: "Select it first. Preview, above the message, shows how it will look.", done: |s, _| s.writing.as_ref().is_some_and(|w| w.looks || crate::md::is_formatted(&w.body.text)) },
        Step { what: "Send it, if you want to", key: "⌘Return", about: "It waits a few seconds before it goes. In that time, press Undo in the note at the bottom, or Z, and it opens again. If you’d rather not send it, press Close and it stays in Drafts.", done: |s, b| s.outbox.len() > b.outbox || (s.writing.is_none() && !s.drafts.is_empty()) },
        Step { what: "Find your drafts", key: "⌘⇧D", about: "What you haven’t sent is here, with what’s set to go later. So is anything Claude or an agent drafts. Only you send it.", done: |s, _| s.page == Page::Drafts },
    ] },
    Tour { id: "keys", name: "Use the keyboard", about: "Move, point, pick and group without the mouse button", steps: &[
        Step { what: "Go to all your mail", key: "⌘4", about: "⌘1 to ⌘4 are the tabs.", done: |s, _| reads_inbox(s) && s.tab == crate::tabs::Tab::All },
        Step { what: "Move down the list", key: "J", about: "K moves up.", done: |s, b| s.open.is_some() && s.open != b.open },
        Step { what: "Point, and mark one read or unread", key: "U", about: "Hold the mouse over a conversation without pressing it, then press U. E, S and Delete work on it the same way.", done: |s, b| s.rows.iter().filter(|r| r.unread).count() != b.unread },
        Step { what: "Pick two or more", key: "⇧↓", about: "Or ⌘-click them. Then a key such as E acts on all of them.", done: |s, _| s.picked.len() > 1 },
        Step { what: "Let go of them", key: "Esc", about: "Esc closes most things, one at a time.", done: |s, _| s.picked.is_empty() },
        Step { what: "Group by sender, or stop", key: "G", about: "Press it again to put it back. A key pressed over a heading acts on everything under it.", done: |s, b| s.layout().group != b.group },
        Step { what: "See every key", key: "", about: "Keyboard Shortcuts, in the Help menu.", done: |s, _| in_settings(s, Pane::Keys) },
    ] },
    Tour { id: "today", name: "Read your day", about: "What Today shows, and answering from it", steps: &[
        Step { what: "Open Today", key: "T", about: "The line at the top sums it up. What has nothing to say doesn’t show.", done: |s, _| s.page == Page::Today },
        Step { what: "Open something on it", key: "", about: "Every line leads to its message. If nothing’s there, press Next.", done: |s, _| s.page == Page::Read && s.open.is_some() },
        Step { what: "Go back", key: "T", about: "With several accounts, the buttons along the top show one mailbox’s day.", done: |s, _| s.page == Page::Today },
        Step { what: "Start an answer", key: "", about: "Press Reply beside someone under Waiting on you. A box opens there, and nothing goes until you press Send.", done: |s, _| s.quick.is_some() },
        Step { what: "Close it", key: "Esc", about: "Open in Full is there for a longer answer.", done: |s, _| s.quick.is_none() },
        Step { what: "Ask about your mail", key: "", about: "The box near the top takes a question, such as when an appointment is. It sends some of your mail to Claude, and only when you press Return. Type in it, or press Next.", done: |s, _| s.asking.question.text.trim().chars().count() > 2 },
    ] },
    Tour { id: "rules", name: "Rules and checklists", about: "Mail that archives itself, and mail that becomes a list", steps: &[
        Step { what: "Open the form for a rule", key: "", about: "New Rule, in the File menu. You needn’t save it.", done: |s, _| s.page == Page::Rule },
        Step { what: "Say who it’s about", key: "", about: "Type a sender’s address, or a place like shop.com. The form says how much of your inbox it takes now.", done: |s, _| s.page == Page::Rule && s.rule.address.text.trim().chars().count() > 2 },
        Step { what: "Save it, or leave it", key: "", about: "Save archives what it says right away, and Undo brings that back. To leave without a rule, go to your inbox. Rules are listed in Settings.", done: |s, b| s.page != Page::Rule || s.rules.len() != b.rules },
        Step { what: "Open the form for a checklist", key: "", about: "Press the + beside Checklists. A list is for mail that comes in the same shape each time, such as a form on your website.", done: |s, _| s.page == Page::ListForm },
        Step { what: "Say what feeds it", key: "", about: "A sender, or words in the subject. If it matches mail you have, choose what names each item.", done: |s, _| s.page == Page::ListForm && (s.list_form.address.text.trim().chars().count() > 2 || s.list_form.says.text.trim().chars().count() > 2) },
        Step { what: "Save it, or cancel", key: "", about: "On a list, ticking an item archives its mail.", done: |s, _| s.page != Page::ListForm },
    ] },
];

/// The one that's open.
pub struct Going {
    pub tour: usize,
    /// Past the last one, it's over.
    pub step: usize,
    before: Before,
    /// Whether the step was done already as it began. Then it has to be done again, or passed.
    was: bool,
    /// When it goes on, once a step has been done.
    ticked: Option<f64>,
}

#[derive(Default)]
pub struct Tours {
    pub going: Option<Going>,
    /// How far each has got, by its id. One that's over is as far as it has steps.
    pub far: HashMap<String, usize>,
    /// Whether the first one is being offered. It's offered once.
    pub offered: bool,
}

impl Tours {
    fn far(&self, t: &Tour) -> usize {
        self.far.get(t.id).copied().unwrap_or(0).min(t.steps.len())
    }
}

impl App {
    pub fn read_tours(&mut self) {
        self.tour.far = self.store.setting("tutorials").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    }

    /// Offers the first tutorial, if it never has been.
    pub fn offer_tour(&mut self) {
        if self.store.setting("tutorial offered").is_none() {
            self.store.set_setting("tutorial offered", "1").ok();
            self.tour.offered = true;
        }
    }

    /// Starts one, or goes on from where it was left.
    pub fn start_tour(&mut self, i: usize) {
        let Some(t) = TOURS.get(i) else { return };
        self.read_tours();
        self.tour.offered = false;
        let far = self.tour.far(t);
        self.go_to_step(i, if far >= t.steps(self).len() { 0 } else { far });
    }

    pub fn go_to_step(&mut self, tour: usize, step: usize) {
        let t = &TOURS[tour];
        let steps = t.steps(self);
        // Going through one again doesn't undo having finished it.
        let far = self.tour.far.entry(t.id.into()).or_default();
        *far = if *far >= steps.len() { *far } else { step };
        self.store.set_setting("tutorials", &serde_json::to_string(&self.tour.far).unwrap_or_default()).ok();
        let before = Before::of(self);
        let was = steps.get(step).is_some_and(|s| (s.done)(self, &before));
        self.tour.going = Some(Going { tour, step, before, was, ticked: None });
    }

    pub fn next_step(&mut self) {
        if let Some((tour, step)) = self.tour.going.as_ref().map(|g| (g.tour, g.step)) {
            self.go_to_step(tour, step + 1);
        }
    }

    /// Looks whether the step has been done. True when the card has something else to show.
    pub fn poll_tour(&mut self, clock: f64, tx: &mut Tx) -> bool {
        // Locked, there's nothing to see and nothing to do.
        if self.lock.on {
            return false;
        }
        let Some(g) = &self.tour.going else { return false };
        let Some(s) = TOURS[g.tour].steps(self).get(g.step) else { return false };
        if let Some(until) = g.ticked {
            if clock < until {
                tx.wake_at(until);
                return false;
            }
            tx.animated();
            self.next_step();
            return true;
        }
        let done = (s.done)(self, &g.before);
        let Some(g) = &mut self.tour.going else { return false };
        if !done {
            g.was = false;
            return false;
        }
        if g.was {
            return false;
        }
        g.ticked = Some(clock + TICKED);
        tx.wake_at(clock + TICKED);
        true
    }
}

/// The card, in the corner of the window.
pub fn card(app: &App, t: &Theme) -> Option<El> {
    let g = app.tour.going.as_ref()?;
    let tour = &TOURS[g.tour];
    let n = tour.steps(app).len();
    let mut out = col().key("tour").role("dialog").label(format!("Tutorial: {}", tour.name)).pin(None, None, Some(20.0), Some(20.0)).w(330.0)
        .px(16.0).pt(12.0).pb(14.0).gap(10.0).radius(14.0).fill(t.bg).border(1.0, t.edge).shadow(8.0, 30.0, t.shadow)
        .transition(Transition::offset(0.0, 24.0).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.34, 0.14), Spring::new(0.2, 0.0))))
        .child(row().w_full().gap(8.0).items_center()
            .child(text(tour.name).font(font(12.5, 600.0)).color(t.accent).truncate().grow(1.0).min_w(0.0))
            .children((g.step < n).then(|| text(format!("{} of {n}", g.step + 1)).font(font(12.0, 500.0)).color(t.soft)))
            .child(el().key("tour-close").role("button").label("Close the tutorial").help("Close. Help keeps your place").focusable(true).size(24.0, 24.0).center().radius(6.0).hover(t.hover)
                .child(icon(&icons::CLOSE, 13.0).color(t.soft)).on_press(|s: &mut App| s.tour.going = None)))
        .child(row().w_full().gap(4.0).children((0..n).map(|i| {
            let past = i < g.step || (i == g.step && g.ticked.is_some());
            el().key(format!("tour-bar-{i}")).grow(1.0).h(4.0).radius(2.0).fill(if past { t.accent } else if i == g.step { t.accent.alpha(0.4) } else { t.field })
        })));
    let said = |s: &str| text(s.to_string()).font(leaded(13.0, 400.0, 19.0)).color(t.soft).wrap().w_full();
    let Some(s) = tour.steps(app).get(g.step) else {
        let next = (g.tour + 1..TOURS.len()).chain(0..g.tour).find(|i| app.tour.far(&TOURS[*i]) < TOURS[*i].steps(app).len());
        out = out.child(text("That’s all of it").key("tour-over").font(font(15.0, 700.0)).color(t.text))
            .child(said("Help has the rest, whenever you want it. Press ? to open it."))
            .child(row().w_full().gap(8.0).mt(2.0)
                .children(next.map(|i| button(t, "tour-another", &format!("Next: {}", TOURS[i].name), true).on_press(move |s: &mut App| s.start_tour(i))))
                .child(button(t, "tour-done", "Done", next.is_none()).on_press(|s: &mut App| s.tour.going = None)));
        return Some(out);
    };
    let ticked = g.ticked.is_some();
    let (back, last) = ((g.step > 0).then_some((g.tour, g.step.saturating_sub(1))), g.step + 1 == n);
    Some(out
        .child(row().w_full().gap(10.0).items_center()
            .child(text(s.what).key("tour-step").font(leaded(15.0, 700.0, 21.0)).color(t.text).wrap().grow(1.0).min_w(0.0))
            .children((!s.key.is_empty()).then(|| el().h(24.0).px(9.0).center().radius(6.0).fill(t.field).border(1.0, t.edge).child(text(s.key).font(font(12.5, 650.0)).color(t.text)))))
        .child(said(crate::practice::instead(s.what).filter(|_| app.practice).unwrap_or(s.about)))
        .child(row().w_full().gap(8.0).items_center().mt(2.0)
            .children(back.map(|(a, b)| button(t, "tour-back", "Back", false).on_press(move |s: &mut App| s.go_to_step(a, b))))
            .child(row().grow(1.0).justify_end().gap(6.0).items_center().children(if ticked {
                vec![icon(&icons::TICK, 15.0).color(t.good), text("Done").key("tour-ticked").font(font(13.0, 600.0)).color(t.good)]
            } else {
                Vec::new()
            }))
            .child(button(t, "tour-next", if last { "Finish" } else { "Next" }, false).on_press(|s: &mut App| s.next_step()))))
}

/// A quiet line that offers the first one, once.
pub fn offer(app: &App, t: &Theme) -> Option<El> {
    app.tour.offered.then(|| {
        row().key("tour-offer").px(16.0).py(12.0).gap(10.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text("New to Letters?").font(font(13.5, 600.0)).color(t.text))
                .child(text("A tutorial shows you around.").font(font(12.5, 400.0)).color(t.soft)))
            .child(button(t, "offer-no", "No Thanks", false).on_press(|s: &mut App| s.tour.offered = false))
            .child(button(t, "offer-yes", "Show Me", true).on_press(|s: &mut App| s.start_tour(0)))
    })
}

/// Every tutorial, with how far each has got.
pub fn list(app: &App, t: &Theme, hair: f32) -> El {
    let lines = TOURS.iter().enumerate().map(|(i, x)| {
        let (far, n) = (app.tour.far(x), x.steps(app).len());
        let on = app.tour.going.as_ref().is_some_and(|g| g.tour == i);
        let (does, said) = if on { ("Open now", String::new()) } else if far >= n { ("Again", "Done".to_string()) } else if far > 0 { ("Go On", format!("{far} of {n}")) } else { ("Start", format!("{n} steps")) };
        let mark = el().size(28.0, 28.0).center().radius(14.0);
        row().w_full().px(16.0).py(9.0).gap(12.0).items_center()
            .child(if far >= n { mark.fill(t.good.alpha(0.16)).child(icon(&icons::TICK, 15.0).color(t.good)) } else { mark.fill(t.accent.alpha(if t.dark { 0.18 } else { 0.1 })).child(text((i + 1).to_string()).font(font(12.5, 700.0)).color(t.accent)) })
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(x.name).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(x.about).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
            .child(text(said).font(font(12.5, 500.0)).color(if far >= n { t.good } else { t.soft }))
            .child(if on { text(does).font(font(12.5, 600.0)).color(t.accent) } else { button(t, &format!("tour-{i}"), does, false).on_press(move |s: &mut App| s.start_tour(i)) })
    });
    let mut all: Vec<El> = lines.collect();
    if app.fits("practice") {
        all.push(row().w_full().px(16.0).py(9.0).gap(12.0).items_center()
            .child(el().size(28.0, 28.0).center().radius(14.0).fill(t.accent.alpha(if t.dark { 0.18 } else { 0.1 })).child(icon(&icons::LETTER, 15.0).color(t.accent)))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text("Practice inbox").font(font(13.5, 600.0)).color(t.text))
                .child(text("Made-up mail to try any of these on. Nothing is sent").font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
            .child(button(t, "open-practice", "Open", false).on_press(crate::pages::go("practice"))));
    }
    col().key("tutorials").w_full().gap(8.0).child(title(t, &icons::TICK, "Tutorials").mt(14.0)).child(group(t, hair, all))
}
