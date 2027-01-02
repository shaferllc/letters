//! The Settings window.

use rune::{Align, Cx, El, Icon, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};

use rune_kit::ScrollBar;

use crate::app::{App, Status, plural};
use crate::sorts::Sort;
use crate::pages::button;
use crate::prefs::Prefs;
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::look;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    /// Everything at a glance.
    #[default]
    Home,
    General,
    Look,
    Mine,
    Accounts,
    Reading,
    Writing,
    Notices,
    Sorting,
    Junk,
    Tidying,
    Rules,
    Activity,
    Privacy,
    Claude,
    Keys,
    /// All of it as JSON.
    Text,
}

#[cfg(test)]
pub fn every() -> [Pane; 17] {
    PANES.map(|(p, ..)| p)
}

const PANES: [(Pane, &str, &str, &Icon); 17] = [
    (Pane::Home, "home", "Overview", &icons::SENT),
    (Pane::General, "general", "General", &icons::GEAR),
    (Pane::Look, "look", "Look", &icons::SUN),
    (Pane::Mine, "mine", "Menus and Sidebar", &icons::ARRANGE),
    (Pane::Accounts, "accounts", "Accounts", &icons::PERSON),
    (Pane::Reading, "reading", "Reading", &icons::LETTER),
    (Pane::Writing, "writing", "Writing", &icons::WRITE),
    (Pane::Notices, "notices", "Notifications", &icons::BELL),
    (Pane::Sorting, "sorting", "Categories", &icons::TAG),
    (Pane::Junk, "junk", "Junk and New Senders", &icons::BIN),
    (Pane::Tidying, "tidying", "Tidying", &icons::ARCHIVE),
    (Pane::Rules, "rules", "Rules", &icons::RULES),
    (Pane::Privacy, "privacy", "Privacy", &icons::SHIELD),
    (Pane::Claude, "claude", "AI", &icons::ASK),
    (Pane::Activity, "activity", "Activity", &icons::ACTIVITY),
    (Pane::Keys, "keys", "Shortcuts", &icons::KEYS),
    (Pane::Text, "text", "Settings as Text", &icons::DRAFT),
];

/// The groups they're listed in, and where each begins.
const GROUPS: [(&str, usize); 4] = [("", 0), ("Mail", 5), ("Keeping It Tidy", 8), ("Letters Itself", 12)];

/// How many years of mail to keep here.
const OFFLINE: [(i64, &str); 5] = [(0, "Only New Mail"), (1, "A Year"), (3, "3 Years"), (5, "5 Years"), (50, "All of It")];

pub const KEYS: [(&str, &str); 56] = [
    ("Everything there is to do with a message", "X, or ⇧F10"), ("From one part of the window to the next", "Tab, then the arrows"),
    ("Next profile", "⌘⇧U"),     ("Dictate a message, or stop", "⌘⇧I"), ("Talk to Letters", "⌘⇧K"),
    ("Letters Help", "?"),
    ("Categorize", "L"), ("Reader view, on or off", "V"), ("Note to yourself", "Y"), ("Open the wheel, or pick what it’s toward", "W"), ("This week’s reading", "⌃⌘R"),
    ("Quick Look at the files", "Space"), ("Mute, or not", "N"), ("Set aside, or put back", "D"), ("Reply later, or not", "Q"),
    ("Everything with this person", "I"), ("Add to Manifest", "B"),
    ("Sum up a conversation", "M"), ("Pin to the top, or not", "."),
    ("Saved replies, while writing", "/"),     ("Today", "T or ⌘T"), ("Clear the inbox, sender by sender", "P or ⌘⇧P"), ("Show headers", "H or ⌘⇧H"), ("Details about a message", "⇧I"), ("Join the next meeting", "⇧J"), ("Live server activity", "⌘⇧L"),
    ("Group by sender, or don’t", "G or ⌘G"),     ("Pointing at a message in the list", "These keys act on it"), ("Junk, or not junk", "!"),
    ("Archive", "E"), ("Delete", "Delete"), ("Delete and block the sender", "⇧D or ⌘⇧Delete"), ("Only the message, or everything", "⌘⇧M"), ("Undo", "Z"), ("Reply", "R"), ("Reply all", "A"), ("Forward", "F"), ("New message", "C or ⌘N"),
    ("Snooze", "S"), ("Mark as unread", "U"), ("Next and previous", "J and K, or the arrows"), ("Select several", "⌘-click, or ⇧-click for a run"),
    ("Select all", "⌘A"), ("Search", "/ or ⌘F"), ("Search all your mail", "⌘⇧F"), ("Find anything", "⌘K"), ("Copy sign-in code", "⌘⇧C"),
    ("Send", "⌘Return"), ("Send later", "⌘⇧Return"), ("Attach files", "⌘⇧A"), ("Tabs", "⌘1 to ⌘4"), ("Drafts", "⌘⇧D"),
    ("Check for mail", "⌘R"), ("Archive everything listed", "⌘⇧E"), ("Open on the web", "O"), ("Settings", "⌘,"),
];

/// The part of Settings a word stands for.
pub fn pane_of(word: &str) -> Option<Pane> {
    PANES.iter().find(|(_, w, ..)| *w == word).map(|(p, ..)| *p)
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    if app.lock.on {
        return crate::lock::view(app, cx);
    }
    cx.keyboard_focus_only();
    cx.press_on_return();
    let (t, kit, hair) = look(app, cx);
    let typed = !app.setting_find.text.trim().is_empty();
    let find = row().w_full().h(30.0).mb(8.0).px(9.0).gap(7.0).items_center().radius(8.0).fill(t.field)
        .child(icon(&icons::SEARCH, 14.0).color(t.soft))
        .child(text_input(&app.setting_find, font(13.0, 400.0)).key("setting-find").label("Find a setting").placeholder("Find a setting", t.faint)
            .on_edit(|s: &mut App| &mut s.setting_find).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().grow(1.0).min_w(0.0).h_full())
        .children(typed.then(|| el().key("setting-clear").role("button").label("Clear").focusable(true).size(18.0, 18.0).center().radius(9.0).hover(t.hover).child(icon(&icons::CLOSE, 11.0).color(t.soft)).on_press(|s: &mut App| s.setting_find.clear())));
    let mut side = col().w(222.0).h_full().fill(t.side).px(10.0)
        .child(el().w_full().h(if app.settings_open && cfg!(target_os = "macos") { 42.0 } else { 12.0 }).window_drag())
        .child(find);
    let mut list = col().role("tablist").label("Settings").focus_group().focus_group_axis(rune::FocusGroupAxis::Vertical).w_full();
    for (i, (pane, key, name, glyph)) in PANES.iter().enumerate() {
        let shows = |p: Pane| !app.practice || crate::practice::has_pane(p);
        if !shows(*pane) {
            continue;
        }
        // A group is named over the first of it that shows.
        if let Some((group, _)) = GROUPS.iter().rfind(|(_, at)| *at <= i).filter(|(g, at)| !g.is_empty() && !PANES[*at..i].iter().any(|(p, ..)| shows(*p))) {
            list = list.child(text(*group).font(font(11.5, 650.0)).color(t.soft).pl(10.0).mt(11.0).mb(3.0));
        }
        let (pane, on) = (*pane, !typed && app.pane == *pane);
        let r = row().key(format!("pane-{key}")).role("tab").checked(on).focus_selected(on).label((*name).to_string()).focusable(true).w_full().h(30.0).px(7.0).gap(9.0).items_center().radius(8.0)
            .child(crate::show::tile(pane, glyph, 21.0))
            .child(text(*name).font(font(13.0, if on { 600.0 } else { 450.0 })).color(if on { t.accent } else { t.text }).truncate())
            .on_press(move |s: &mut App, tx: &mut Tx| s.turn_pane(pane, tx));
        list = list.child(if on { r.fill(t.accent.alpha(if t.dark { 0.18 } else { 0.11 })) } else { r.hover(t.hover) });
    }
    side = side.child(list);
    let name = PANES.iter().find(|(p, ..)| *p == app.pane).map_or(&"", |(_, _, n, _)| n);
    let about = *name;
    side = side.child(el().grow(1.0)).child(row().key("suggest-setting").role("button").label("Suggest a Change").focusable(true).w_full().h(29.0).px(10.0).mb(12.0).gap(9.0).items_center().radius(7.0).hover(t.hover)
        .child(icon(&icons::ASK, 16.0).color(t.soft)).child(text("Suggest a Change").font(font(13.0, 450.0)).color(t.soft))
        .on_press(move |s: &mut App, tx: &mut Tx| s.open_wish_in_settings(about, tx)));
    let s = Set { app, t: &t, hair, find: typed.then(|| app.setting_find.text.trim().to_lowercase().replace('’', "'")), found: std::cell::RefCell::default() };
    // What's beside the list, without its edges.
    let wide = (cx.window_size().0 - 223.0 - 56.0).clamp(320.0, 1000.0);
    let (name, body) = if typed { ("Found", s.search()) } else { (*name, match app.pane {
        Pane::Home => {
            let shown: Vec<_> = PANES.iter().filter(|(p, ..)| !app.practice || crate::practice::has_pane(*p)).copied().collect();
            crate::show::home(app, &t, wide, &shown)
        }
        Pane::General => s.general(),
        Pane::Look => crate::show::looks(app, &t, wide).child(s.looks()),
        Pane::Mine => {
            let tab = |key: &str, name: &str, on: bool| crate::pages::choice(&t, key.to_string(), "tab", name.to_string(), name, app.arranging == on).on_press(move |s: &mut App, tx: &mut Tx| { s.arranging = on; tx.animated(); });
            let top = row().child(crate::pages::track(&t, "tablist", vec![tab("mine-layouts", "Layouts", false), tab("mine-arrange", "Arrange Each Place", true)]));
            let page = col().w_full().gap(14.0).child(top);
            if app.arranging { page.child(crate::mine::page(app, &t, hair, wide)) } else { page.child(crate::shape::gallery(app, &t, wide)).child(s.card(s.shapes())) }
        }
        Pane::Text => crate::sheet::page(app, &t, hair),
        Pane::Accounts => s.accounts(),
        Pane::Reading => s.reading(),
        Pane::Writing => s.writing(),
        Pane::Notices => s.notices(),
        Pane::Sorting => crate::craft::page(app, &t, hair, wide).unwrap_or_else(|| s.sorting()),
        Pane::Junk => s.junk(),
        Pane::Tidying => s.tidying(),
        Pane::Rules => crate::pages::rules(app, &t, hair),
        Pane::Activity => s.activity(),
        Pane::Privacy => s.privacy(),
        Pane::Claude => s.claude(),
        Pane::Keys => s.keys(),
    }) };
    let status = (!typed && app.pane == Pane::Text).then(|| crate::sheet::status(app, &t, hair));
    let mut root = row().w_full().h_full().fill(t.bg).child(side).child(el().w(hair).h_full().fill(t.edge)).child(
        col().grow(1.0).min_w(0.0).h_full().child(col().key("settings-body").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().items_center().px(28.0).pt(22.0).pb(40.0).child(col().w_full().max_w(1000.0).gap(12.0)
                .children(if typed { Some(text(name).role("heading").font(font(20.0, 700.0)).color(t.text).mb(2.0)) } else { (app.pane != Pane::Home).then(|| crate::show::banner(app, &t, app.pane, name, wide)) })
                .child(body)))
            .scroll_bar(&kit)).children(status),
    );
    root = root.children(crate::wish::view(app, &t, true));
    if let Some(req) = app.menu.as_ref().filter(|_| app.settings_open) {
        let mut layer = Vec::new();
        rune_kit::Menu::from_popup_menu("menu", req, |s: &mut App, picked: Option<&str>, tx: &mut Tx| {
            s.menu = None;
            tx.resolve_popup_menu(picked);
        })
        .build(&kit, &mut layer);
        root = root.children(layer);
    }
    root
}

struct Set<'a> {
    app: &'a App,
    t: &'a Theme,
    hair: f32,
    /// What's typed to find a setting, and the lines that say it.
    find: Option<String>,
    found: std::cell::RefCell<Vec<El>>,
}

type Change = fn(&mut Prefs, &str);

impl Set<'_> {
    fn head(&self, name: &str) -> El {
        text(name.to_string()).role("heading").font(font(13.0, 700.0)).color(self.t.soft).mt(14.0).pl(2.0)
    }

    fn card(&self, lines: Vec<El>) -> El {
        let last = lines.len().saturating_sub(1);
        let t = self.t;
        col().w_full().clip_rounded(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).children(lines.into_iter().enumerate().map(|(i, l)| {
            col().w_full().child(l).children((i < last).then(|| row().w_full().px(16.0).child(el().grow(1.0).h(self.hair).fill(t.edge))))
        }))
    }

    /// Every setting that says what's typed, ready to change where it's found.
    fn search(&self) -> El {
        let mut out = col().w_full().gap(8.0);
        let mut any = false;
        type Part = for<'a, 'b> fn(&'a Set<'b>) -> El;
        let parts: [(Pane, Part); 11] = [
            (Pane::General, |s| s.general()), (Pane::Look, |s| s.looks()), (Pane::Accounts, |s| s.accounts()), (Pane::Reading, |s| s.reading()), (Pane::Writing, |s| s.writing()), (Pane::Notices, |s| s.notices()),
            (Pane::Sorting, |s| s.sorting()), (Pane::Junk, |s| s.junk()), (Pane::Tidying, |s| s.tidying()), (Pane::Privacy, |s| s.privacy()), (Pane::Claude, |s| s.claude()),
        ];
        for (pane, part) in parts.into_iter().filter(|(p, _)| !self.app.practice || crate::practice::has_pane(*p)) {
            part(self);
            let lines = self.found.take();
            if !lines.is_empty() {
                any = true;
                out = out.child(self.head(PANES.iter().find(|(p, ..)| *p == pane).map_or("", |(_, _, n, _)| n))).child(self.card(lines));
            }
        }
        if any { out } else { out.child(text("No setting says that. Try one word").key("setting-none").font(font(13.5, 400.0)).color(self.t.soft)) }
    }

    fn line(&self, name: &str, about: &str, end: El) -> El {
        let t = self.t;
        let line = row().w_full().px(16.0).py(11.0).gap(18.0).items_center()
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(name.to_string()).font(font(13.5, 550.0)).color(t.text).wrap().w_full())
                .children((!about.is_empty()).then(|| text(about.to_string()).font(leaded(12.5, 400.0, 18.0)).color(t.soft).wrap().w_full())))
            .child(end);
        // While something's being looked for, only the lines that say it are kept.
        if let Some(typed) = &self.find {
            let said = format!("{name} {about}").to_lowercase().replace('’', "'");
            if typed.split_whitespace().all(|w| said.contains(w)) {
                self.found.borrow_mut().push(line);
            }
            return el();
        }
        line
    }

    /// A switch, for something that's on or off.
    fn switch(&self, key: &str, name: &str, on: bool, go: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        switch(self.t, key, name, on).on_press(go)
    }
}

/// A switch by itself.
pub fn switch(t: &Theme, key: &str, name: &str, on: bool) -> El {
    {
        let track = if on { t.accent } else { t.faint.alpha(0.45) };
        row().key(key.to_string()).role("switch").checked(on).label(name.to_string()).focusable(true)
            .size(42.0, 25.0).px(3.0).items_center().radius(12.5).fill(track).press_scale(0.94)
            // It slides across rather than being somewhere else.
            .child(el().size(19.0, 19.0).radius(9.5).fill(rune::Color::srgb(0xFFFFFF)).shadow(1.0, 3.0, rune::Color::srgba(0x00000040)).offset(if on { 17.0 } else { 0.0 }, 0.0))
    }
}

impl Set<'_> {

    fn flips(&self, key: &'static str, name: &str, about: &str, on: bool, change: fn(&mut Prefs, bool)) -> El {
        self.line(name, about, self.switch(key, name, on, move |s: &mut App, tx: &mut Tx| s.prefer(|p| change(p, !on), tx)))
    }

    /// A few choices side by side, or a list to pick from when there are many.
    fn choose(&self, key: &str, name: &str, about: &str, now: &str, from: &[(&str, &str)], change: Change) -> El {
        let t = self.t;
        let long = from.len() > 3 || from.iter().map(|(_, l)| l.chars().count() + 4).sum::<usize>() > 38;
        if long {
            let shown = from.iter().find(|(v, _)| *v == now).map_or(now, |(_, l)| l).to_string();
            let all: Vec<(String, String, bool)> = from.iter().map(|(v, l)| ((*v).to_string(), (*l).to_string(), *v == now)).collect();
            let anchor = key.to_string();
            return self.line(name, about, row().key(key.to_string()).role("button").label(format!("{name}: {shown}. Change it")).focusable(true)
                .h(30.0).pl(12.0).pr(8.0).gap(6.0).items_center().radius(8.0).fill(t.field).hover(t.hover)
                .child(text(shown).font(font(13.0, 550.0)).color(t.text))
                .child(icon(&icons::DOWN, 12.0).color(t.soft))
                .on_press(move |_: &mut App, tx: &mut Tx| {
                    // An empty choice needs an id too, so each has something before it.
                    let menu = all.iter().fold(PopupMenu::new(), |m, (v, l, on)| m.item(PopupItem::new(format!("={v}"), l.clone()).checked(*on)));
                    tx.popup_menu(menu, anchor.as_str(), move |s: &mut App, picked, tx| {
                        if let Some(v) = picked.and_then(|p| p.strip_prefix('=')) {
                            s.prefer(|p| change(p, v), tx);
                        }
                    });
                }));
        }
        self.line(name, about, crate::pages::choices(t, from.iter().map(|(value, label)| {
            let (on, value) = (*value == now, (*value).to_string());
            crate::pages::choice(t, format!("{key}-{value}"), "radio", format!("{name}: {label}"), label, on)
                .on_press(move |s: &mut App, tx: &mut Tx| s.prefer(|p| change(p, &value), tx))
        }).collect()))
    }

    /// Accent colours, as dots.
    fn accents(&self) -> El {
        let t = self.t;
        let now = &self.app.prefs.accent;
        self.line("Accent", crate::theme::ACCENTS.iter().find(|(w, ..)| w == now).map_or("", |(_, n, ..)| n), row().gap(8.0).children(crate::theme::ACCENTS.iter().map(|(word, name, light, night)| {
            let on = word == now;
            let c = rune::Color::srgb(if t.dark { *night } else { *light });
            el().key(format!("accent-{word}")).role("radio").checked(on).focus_selected(on).label(format!("Accent: {name}")).help(*name).focusable(true).size(26.0, 26.0).center().radius(13.0)
                .border(2.0, if on { c } else { c.alpha(0.0) })
                .child(el().size(18.0, 18.0).radius(9.0).fill(c).scale(if on { 0.88 } else { 1.0 }))
                .on_press(move |s: &mut App, tx: &mut Tx| s.prefer(|p| p.accent = (*word).into(), tx))
        })))
    }

    /// Colours, movement and how much is on screen. What has a picture is only a line here while it's being
    /// looked for.
    fn looks(&self) -> El {
        let p = &self.app.prefs;
        if self.find.is_none() {
            return col().w_full().gap(8.0).child(self.head("The list, movement and sound")).child(self.card(self.moves()));
        }
        col().w_full().gap(8.0)
            .child(self.card(vec![
                self.choose("theme", "Appearance", "", &p.theme, &[("system", "Match Mac"), ("light", "Light"), ("dark", "Dark")], |p, v| p.theme = v.into()),
                self.choose("look", "Look", "", &p.look, &crate::theme::LOOKS, |p, v| p.look = v.into()),
                self.accents(),
            ]))
            .child(self.head("The list and movement"))
            .child(self.card(vec![
                self.choose("rows", "List", "Compact shows more at once, without previews", if p.compact { "compact" } else if p.airy { "roomy" } else { "comfortable" }, &[("compact", "Compact"), ("comfortable", "Comfortable"), ("roomy", "Roomy")], |p, v| (p.compact, p.airy) = (v == "compact", v == "roomy")),
            ]))
            .child(self.card(self.moves()))
    }

    /// How the window is divided.
    fn shapes(&self) -> Vec<El> {
        let p = &self.app.prefs;
        vec![
            self.choose("side-show", "Sidebar", "Pictures say their name when you point at them. ⌃⌘S goes from one to the next", &p.side_show, &[("", "Full"), ("icons", "Pictures"), ("hidden", "None")], |p, v| p.side_show = v.into()),
            self.choose("tucks", "Messages open", "Drag the line between columns to make them wider or narrower. Press it twice to put it back", if p.tucks { "over" } else { "" }, &[("", "Beside the List"), ("over", "In Its Place")], |p, v| p.tucks = v == "over"),
        ]
    }

    fn moves(&self) -> Vec<El> {
        let p = &self.app.prefs;
        vec![
            self.choose("motion", "Movement", "Calm keeps the fades and drops the rest", &p.motion, &[("", "Match Mac"), ("all", "Full"), ("none", "Calm")], |p, v| p.motion = v.into()),
            self.flips("map", "Map of categories", "A bar and a chip for each category over the Other and All tabs, to show only some", p.map, |p, on| p.map = on),
            self.choose("hover", "On a message you point at", "Pictures say their name right away. Which ones there are is in Menus and Sidebar", &p.hover, &[("icons", "Icons"), ("words", "Words"), ("off", "Nothing")], |p, v| p.hover = v.into()),
            self.choose("wide", "Width of the list", "", &p.wide, &[("narrow", "Narrow"), ("", "Usual"), ("wide", "Wide")], |p, v| p.wide = v.into()),
            self.flips("keeps-kinds", "Remember what’s picked on the map", "Each mailbox and tab keeps its own categories", p.keeps_kinds, |p, on| p.keeps_kinds = on),
            self.flips("side-counts", "Counts in the sidebar", "How much is in each place", p.side_counts, |p, on| p.side_counts = on),
            self.flips("sounds", "Sounds", "A soft one for sending, archiving and an empty inbox", p.sounds, |p, on| p.sounds = on),
        ]
    }

    fn general(&self) -> El {
        let p = &self.app.prefs;
        col().w_full().gap(8.0)
            .child(self.card(vec![
                self.flips("home", "Open on Today", "Who’s waiting, what’s due and what broke. Otherwise Letters opens on your mail", p.home, |p, on| p.home = on),
                self.choose("tab", "First tab", "", &p.tab, &[("tab-people", "People"), ("tab-rest", "Other"), ("tab-all", "All")], |p, v| p.tab = v.into()),
            ]))
            .child(self.head("Time"))
            .child(self.card(vec![
                self.flips("day-long", "24-hour clock", "17:30 instead of 5:30 PM", p.day_long, |p, on| p.day_long = on),
                self.flips("monday", "Weeks begin on Monday", "In the calendar", p.monday, |p, on| p.monday = on),
            ]))
            .child(self.head("Menu bar and Dock"))
            .child(self.card(vec![
                self.flips("menu-bar", "Show Letters in the menu bar", "Closing the window leaves it running there. Without this, closing the window quits", p.menu_bar, |p, on| p.menu_bar = on),
                self.flips("rings", "Move the icon", "It rocks when mail comes and flies off when you send", p.rings, |p, on| p.rings = on),
                self.choose("counts", "Count", "Unread conversations", &p.counts, &[("people", "People"), ("all", "Everything"), ("none", "Nothing")], |p, v| p.counts = v.into()),
                self.flips("badge", "Show the count on the Dock icon", "", p.badge, |p, on| p.badge = on),
            ]))
            .child(self.head("Email links"))
            .child(self.card(vec![self.line("Open email links here", "Pressing an address on a web page starts a message in Letters. macOS asks you to confirm", button(self.t, "be-default", "Use Letters", false).on_press(|s: &mut App| s.be_default()))]))
            .child(self.head("Updates"))
            .child(self.card(vec![
                self.flips("updates", "Look for new versions", "A few times a day, with this Mac’s GitHub sign-in. Nothing is put in until you say so", p.updates, |p, on| p.updates = on),
                self.line(&format!("Letters {}", crate::updates::VERSION), "", row().gap(8.0)
                    .child(button(self.t, "news", "What’s New", false).on_press(|s: &mut App, tx: &mut Tx| s.command("news", tx)))
                    .child(button(self.t, "look-for-update", self.app.updates.doing.unwrap_or("Check Now"), false).on_press(|s: &mut App, tx: &mut Tx| s.command("look-for-update", tx)))),
            ]))
            .child(self.head("While Letters is closed"))
            .child(self.card(vec![self.line(
                "Look in every 5 minutes",
                "Keeps rules, notifications and messages set for later going after you quit",
                self.switch("background", "Look in every 5 minutes", self.app.background, |s, tx| s.command("background", tx)),
            )]))
    }

    /// A line of text that's kept as a setting, changed in place.
    fn kept(&self, key: String, name: &str, hint: &'static str, lines: bool) -> El {
        let t = self.t;
        let now = self.app.store.setting(&key).unwrap_or_default();
        if let Some((_, edit)) = self.app.editing.as_ref().filter(|(k, _)| *k == key) {
            let input = text_input(edit, leaded(13.5, 400.0, 20.0)).key("editing").label(name.to_string()).test_id(crate::shy::PICTURE).placeholder(hint, t.faint)
                .w_full().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring()
                .on_edit(|s: &mut App| &mut s.editing.as_mut().expect("something is being changed").1);
            let input = if lines {
                input.min_h(80.0).on_submit(|s: &mut App, _: &mut Tx| {
                    if let Some((_, e)) = &mut s.editing {
                        e.insert("\n");
                    }
                })
            } else {
                input.single_line().h(24.0).align_y(Align::Center).on_submit(save)
            };
            return col().w_full().px(16.0).py(11.0).gap(9.0)
                .child(text(name.to_string()).font(font(13.5, 550.0)).color(t.text))
                .child(col().w_full().px(10.0).py(8.0).radius(8.0).fill(t.field).child(input))
                .child(row().gap(8.0)
                    .child(button(t, "save-editing", "Save", true).on_press(save))
                    .child(button(t, "cancel-editing", "Cancel", false).on_press(|s: &mut App, tx: &mut Tx| {
                        s.editing = None;
                        tx.blur();
                    })));
        }
        let value = now.clone();
        self.line(name, if now.is_empty() { "None" } else { &now }, button(t, &format!("edit-{key}"), if now.is_empty() { "Add" } else { "Change" }, false).on_press(move |s: &mut App, tx: &mut Tx| {
            s.editing = Some((key.clone(), TextEdit::new(value.clone())));
            tx.focus("editing", false);
            tx.scroll_into_view_in("settings-body", "save-editing");
        }))
    }

    fn accounts(&self) -> El {
        let (app, t) = (self.app, self.t);
        let mut out = col().w_full().gap(8.0);
        if app.accounts.len() > 1 {
            out = out.child(self.head("Profiles")).child(self.card(crate::profiles::lines(app, t)))
                .child(text("Accounts that belong together, such as work and home. Pick one on top of the sidebar to see only its mail. Outside its hours it doesn’t notify, except for people you marked as important.").font(leaded(12.5, 400.0, 18.0)).color(t.soft).wrap().w_full().px(2.0))
                .child(self.head("Accounts"));
        }
        if app.accounts.iter().any(|a| a.kind != crate::provider::Kind::Proton) && self.find.is_none() {
            out = out.child(self.card(vec![crate::phone::part(app, t)])).child(el().h(6.0));
        }
        for a in app.in_sight() {
            let (again, gone) = (a.email.clone(), a.email.clone());
            let how = match &a.status {
                Status::Denied => "Needs signing in again".to_string(),
                Status::Offline(why) => why.clone(),
                _ => format!("{}, working", if a.kind == crate::provider::Kind::Other { crate::servers::of(&a.email).map_or_else(|| "IMAP".into(), |s| s.name) } else { a.kind.name().to_string() }),
            };
            let bad = matches!(a.status, Status::Denied | Status::Offline(_));
            let mut lines = vec![
                row().w_full().px(16.0).py(12.0).gap(12.0).items_center()
                    .child(crate::ui::avatar(app, &a.email, &app.my_name(&a.email), false, 34.0))
                    .child(col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(a.email.clone()).font(font(14.0, 650.0)).color(t.text).truncate().w_full())
                        .child(text(how).font(leaded(12.5, 400.0, 18.0)).color(if bad { t.danger } else { t.soft }).wrap().w_full()))
                    .child(button(t, &format!("again-{}", a.email), "Sign In Again", bad).on_press(move |s: &mut App, tx: &mut Tx| {
                        s.sign_in_again(&again, tx);
                        tx.focus_window("main");
                    })),
                self.kept(format!("name {}", a.email), "Your name on messages", "Tom Shafer", false),
                self.kept(format!("signature {}", a.email), "Signature", "Your name, a title, a phone number", true),
            ];
            lines.push(self.kept(format!("aliases {}", a.email), if a.kind == crate::provider::Kind::Google { "Other addresses you send from (set up in Gmail first)" } else { "Other addresses you send from, with spaces between" }, "info@example.com", false));
            let (taken, into) = (a.email.clone(), a.email.clone());
            match &app.places.copying {
                Some(c) if c.account == a.email => {
                    let how = if c.all == 0 { "Beginning…".to_string() } else { format!("{} of {}", c.done, plural(c.all, "message")) };
                    lines.push(self.line(if c.out { "Copying all of it" } else { "Putting the file’s mail in" }, &how, button(t, "stop-copy", "Stop", false).on_press(|s: &mut App| s.stop_copy())));
                }
                _ => match &app.places.to_import {
                    Some((to, file, n)) if *to == a.email => lines.push(self.line(
                        &format!("Put {} in {to}?", plural(*n, "message")), &format!("From {}, into a folder named Imported", file.file_name().unwrap_or_default().to_string_lossy()),
                        row().gap(8.0).child(button(t, "import-no", "Cancel", false).on_press(|s: &mut App| s.places.to_import = None)).child(button(t, "import-yes", "Put Them In", true).on_press(|s: &mut App| s.import_now())))),
                    _ => lines.push(self.line("Take a copy, or add one", "Everything in the account, as MBOX files that other mail apps read. Junk and the trash are left out", row().gap(8.0)
                        .child(button(t, &format!("import-{}", a.email), "Import…", false).on_press(move |s: &mut App, tx: &mut Tx| s.import(&into, tx)))
                        .child(button(t, &format!("export-{}", a.email), "Export…", false).on_press(move |s: &mut App, tx: &mut Tx| s.export(&taken, tx))))),
                },
            }
            lines.push(self.line("Remove this account", "Its mail stays with the service. The copy here and the kept password go", button(t, &format!("remove-{}", a.email), "Remove…", false).on_press(
                move |s: &mut App, tx: &mut Tx| {
                    let gone = gone.clone();
                    let menu = rune::PopupMenu::new().item(rune::PopupItem::new("remove", format!("Remove {gone}")));
                    let from = format!("remove-{gone}");
                    let _ = &s;
                    tx.popup_menu(menu, from.as_str(), move |s: &mut App, picked, tx| {
                        if picked.is_some() {
                            s.remove_account(&gone, tx);
                        }
                    });
                },
            )));
            out = out.child(self.card(lines)).child(el().h(6.0));
        }
        out.child(row().child(button(t, "add-account-here", "Add Account", true).on_press(|s: &mut App, tx: &mut Tx| {
            s.command("add-account", tx);
            tx.focus_window("main");
        })))
    }

    fn reading(&self) -> El {
        let p = &self.app.prefs;
        let does: &[(&str, &str)] = &[("archive", "Archive"), ("delete", "Delete"), ("mark", "Read"), ("snooze", "Snooze"), ("nothing", "Nothing")];
        col().w_full().gap(8.0)
            .child(self.card(vec![
                self.flips("marks-read", "Mark as read when opened", "", p.marks_read, |p, on| p.marks_read = on),
                self.choose("after", "After archiving or deleting", "", &p.after, &[("next", "Open the next one"), ("list", "Go back to the list")], |p, v| p.after = v.into()),
                self.flips("folds", "Fold what you’ve read", "In a conversation of three or more, messages you’ve seen shrink to a line", p.folds, |p, on| p.folds = on),
            ]))
            .child(self.head("How mail looks"))
            .child(self.card(vec![
                self.choose("size", "Text size", "For messages shown as text", &p.size.to_string(), &[("13", "Small"), ("14", "Medium"), ("16", "Large"), ("18", "Larger")], |p, v| p.size = v.parse().unwrap_or(14)),
                self.choose("face", "Typeface", "For messages shown as text", &p.face, &crate::theme::FACES, |p, v| p.face = v.into()),
                self.flips("designed", "Show people’s mail as designed", "Newsletters always are. People’s mail is plain text unless you turn this on", p.designed, |p, on| p.designed = on),
                self.flips("dark-mail", "Darken designed mail", "When Letters is dark, newsletters and receipts are too. Their pictures stay as they are, a little softer", p.dark_mail, |p, on| p.dark_mail = on),
            ]))
            .child(self.head("The list"))
            .child(self.card(vec![
                self.flips("hats", "Cards over messages", "What a delivery, a bill, an order, a trip, an offer or an alert is about, drawn over its message", p.hats, |p, on| p.hats = on),
                self.line("Which have one", "", row().gap(6.0).flex_wrap().justify_end().children(crate::hat::ALL.iter().map(|(word, name)| {
                    let on = !p.hats_off.iter().any(|o| o == word);
                    crate::pages::choice(self.t, format!("hat-on-{word}"), "checkbox", (*name).to_string(), name, on).on_press(move |s: &mut App, tx: &mut Tx| { s.prefer(|p| if on { p.hats_off.push((*word).into()) } else { p.hats_off.retain(|o| o != word) }, tx); s.hats.clear(); s.look_at_hats(); })
                }))),
                self.flips("maps", "Maps on deliveries", "Of the city it’s going to, drawn by Apple Maps. Only the city and state are asked about, never the street", p.maps, |p, on| p.maps = on),
                self.flips("glance", "Show what mail is about", "Bills, codes, packages, events, prices and files show on each message, to press there", p.glance, |p, on| p.glance = on),
            ]))
            .child(self.head("With the mouse"))
            .children(self.find.is_none().then(|| crate::show::swipes(self.t, p)))
            .child(self.card(vec![
                self.choose("right-click", "Right-click opens", "The other one is an Option-click away. Holding the mouse down opens the wheel either way", if p.wheel { "wheel" } else { "menu" }, &[("menu", "The menu"), ("wheel", "The wheel")], |p, v| p.wheel = v == "wheel"),
                self.flips("points", "Keys act on the message you point at", "Hold the mouse over one and press E, Delete, S or U. Off, they act on the open one", p.points, |p, on| p.points = on),
                self.choose("right", "A long swipe to the right", "With two fingers", &p.right, does, |p, v| p.right = v.into()),
                self.choose("left", "A long swipe to the left", "", &p.left, does, |p, v| p.left = v.into()),
            ]))
    }

    fn writing(&self) -> El {
        let p = &self.app.prefs;
        let mut from: Vec<(&str, &str)> = vec![("", "First account")];
        from.extend(self.app.in_sight().map(|a| (a.email.as_str(), a.email.as_str())));
        let days = p.remind.to_string();
        let mut lines = vec![
            self.choose("wait", "Time to call a message back", "After you press Send", &p.wait.to_string(), &[("5", "5 seconds"), ("10", "10"), ("20", "20"), ("30", "30")], |p, v| p.wait = v.parse().unwrap_or(10)),
            self.choose("remind", "Tell me if no one answers", "To start with. You can change it on each message", &days, &[("0", "Off"), ("2", "2 days"), ("4", "4 days"), ("7", "A week")], |p, v| p.remind = v.parse().unwrap_or(0)),
        ];
        if self.app.accounts.len() > 1 {
            let t = self.t;
            let now = p.from.clone();
            lines.push(col().w_full().px(16.0).py(11.0).gap(6.0)
                .child(text("New messages go from").font(font(13.5, 550.0)).color(t.text).mb(2.0))
                .children(from.into_iter().map(|(value, label)| {
                    let (on, value) = (value == now, value.to_string());
                    row().key(format!("from-{value}")).role("radio").checked(on).focus_selected(on).label(label.to_string()).focusable(true).w_full().h(26.0).gap(9.0).items_center()
                        .child(el().size(16.0, 16.0).center().radius(8.0).fill(if on { t.accent } else { t.faint.alpha(0.35) }).children(on.then(|| el().size(6.0, 6.0).radius(3.0).fill(t.on_accent))))
                        .child(text(label.to_string()).font(font(13.0, 400.0)).color(t.text).truncate())
                        .on_press(move |s: &mut App, tx: &mut Tx| s.prefer(|p| p.from.clone_from(&value), tx))
                })));
        }
        lines.push(self.flips("checks", "Look over messages first", "Brings up a missing attachment, the wrong account, a misspelled name or a question left open. Pressing Send again sends it", p.checks, |p, on| p.checks = on));
        if p.checks {
            lines.push(self.flips("tone", "Mention the tone too", "Says when a message may sound sharp, runs long, or says it has a question and doesn’t ask it. Worked out on this Mac", p.tone, |p, on| p.tone = on));
        }
        lines.push(self.choose("anywhere", "Write from any app", self.app.jot.trouble.as_deref().unwrap_or("Opens a small window for a new message, wherever you are"), &p.anywhere, &crate::jot::KEYS, |p, v| p.anywhere = v.into()));
        lines.push(self.flips("rich", "Formatting", "Bold, links and lists while you write, with **marks** or the buttons. A message with none still goes as plain text", p.rich, |p, on| p.rich = on));
        lines.push(self.flips("promises", "Notice promises", "When you write something like “I’ll send it Friday”, Letters offers to remind you", p.promises, |p, on| p.promises = on));
        let mut saved: Vec<El> = self.app.snips().into_iter().map(|s| self.kept(s.key, &s.name, "Its name\nThe reply. {name}, {company}, {today}, {friday}, {times} and more fill themselves in", true)).collect();
        if let Some((key, _)) = self.app.editing.as_ref().filter(|(k, _)| k.starts_with("reply ") && self.app.store.setting(k).is_none_or(|v| v.is_empty())) {
            saved.push(self.kept(key.clone(), "New reply", "Its name\nThe reply. {name}, {company}, {today}, {friday}, {times} and more fill themselves in", true));
        }
        if saved.is_empty() {
            saved.push(self.line("None yet", "Type / while writing to put one in, or to save what you’ve written", el()));
        }
        let new = button(self.t, "new-reply", "New Reply", false).on_press(|s: &mut App, tx: &mut Tx| {
            s.editing = Some((s.next_snip(), TextEdit::new("")));
            tx.focus("editing", false);
            tx.scroll_into_view_in("settings-body", "save-editing");
        });
        col().w_full().gap(8.0).child(self.card(lines))
            .child(row().w_full().items_center().child(self.head("Saved replies").grow(1.0)).child(new))
            .child(self.card(saved))
            .child(self.head("Large files"))
            .child(self.card(vec![
                self.line("Folder", &self.app.store.setting(crate::bulky::FOLDER).filter(|f| !f.is_empty()).unwrap_or_else(|| "One of yours that’s on the web, on a server or through a sync service".into()),
                    button(self.t, "large-folder", "Choose…", false).on_press(|s: &mut App, tx: &mut Tx| s.pick_large_folder(tx))),
                self.kept(crate::bulky::ADDRESS.into(), "Its web address", "https://files.example.com/mail", false),
            ]))
            .child(text("What’s too large to attach is copied there, and the message gets a link. Files stay until you delete them.").font(font(12.5, 400.0)).color(self.t.soft).wrap().w_full().pl(2.0))
            .child(text("Names and signatures are under Accounts.").font(font(12.5, 400.0)).color(self.t.soft).pl(2.0))
    }

    fn notices(&self) -> El {
        let (app, t) = (self.app, self.t);
        let p = &app.prefs;
        let kinds = crate::notices::KINDS.iter().map(|(kind, name, about)| {
            let on = app.is_told(kind);
            self.line(name, about, self.switch(&format!("notify-{kind}"), name, on, move |s, _| s.set_told(kind, !on)))
        });
        let mut lines: Vec<El> = kinds.collect();
        lines.push(self.flips("quiet", "Quiet from 10 PM to 7 AM", "Only sign-in codes come through, and people you mark as important", p.quiet, |p, on| p.quiet = on));
        let picked: Vec<El> = app.watched.iter().map(|a| {
            let who = a.clone();
            self.line(a, "", button(t, &format!("unwatch-{a}"), "Stop", false).on_press(move |s: &mut App| s.watch(&who, false)))
        }).collect();
        let picked = if picked.is_empty() { vec![self.line("None yet", "Right-click a message, choose From, then Notify Me", el())] } else { picked };
        col().w_full().gap(8.0).child(self.card(lines)).child(self.head("Senders you always hear about")).child(self.card(picked))
    }

    fn digest_lines(&self) -> Vec<El> {
        let (app, t) = (self.app, self.t);
        let mut out = vec![self.choose("digest-hour", "Make it up at", "Mail from these senders waits, and comes together on Today", &app.prefs.digest_hour.to_string(), &[("7", "7 AM"), ("12", "Noon"), ("17", "5 PM")], |p, v| p.digest_hour = v.parse().unwrap_or(7))];
        out.extend(app.digest.iter().map(|a| {
            let gone = a.clone();
            self.line(a, "In the digest", button(t, &format!("undigest-{a}"), "Take Out", false).on_press(move |s: &mut App| s.set_digest(&gone, false)))
        }));
        out.extend(app.noisy().into_iter().map(|(a, name, n)| {
            let put = a.clone();
            self.line(&name, &format!("{a} · {} this month", plural(n, "message")), button(t, &format!("digest-{a}"), "Add", false).on_press(move |s: &mut App| s.set_digest(&put, true)))
        }));
        if !app.mutes.is_empty() {
            out.push(self.line("Muted conversations", &plural(app.mutes.len(), "conversation"), button(t, "unmute-all", "Unmute All", false).on_press(|s: &mut App| s.unmute_all())));
        }
        out
    }

    /// Who gets in, and what's junk.
    fn junk(&self) -> El {
        let (app, t) = (self.app, self.t);
        let p = &app.prefs;
        let mut placed: Vec<(&String, &String)> = app.placed.iter().collect();
        placed.sort();
        let placed: Vec<El> = placed.into_iter().map(|(who, tab)| {
            let gone = who.clone();
            self.line(who, &format!("Always in {}", crate::tabs::Tab::of(tab).map_or("", |t| t.name())), button(t, &format!("unplace-{who}"), "Forget", false).on_press(move |s: &mut App| s.unplace(&gone)))
        }).collect();
        let mut out = col().w_full().gap(8.0)
            .child(self.card(vec![
                self.choose("gate", "Who gets in", "Mail from everyone else waits, untouched, in Who Gets In. Codes, invitations and answers to you come straight through", if !p.door { "all" } else if p.strict { "allowed" } else { "known" }, &[("allowed", "Only people I allow"), ("known", "Anyone who’s written before"), ("all", "Everyone")], |p, v| (p.door, p.strict) = (v != "all", v == "allowed")),
                self.kept("pass phrase".into(), "Pass phrase", "Six letters or more, such as: blue heron", false),
                self.flips("block-leaves", "Blocking unsubscribes too", "Asks a real list to stop when you block it, in the background. A scam is never asked, since that tells them someone’s there", p.block_leaves, |p, on| p.block_leaves = on),
                self.flips("finds-blocked", "Search finds blocked mail", "Mail from people you blocked waits in Blocked, under Folders. This has the search box look there too", p.finds_blocked, |p, on| p.finds_blocked = on),
                self.choose("junk", "Move junk for me", "To the junk folder at your mail service. Every move is in Activity, and Not Junk brings it back", &p.junk, &[("sure", "When it’s sure"), ("all", "Any suspect"), ("never", "Never")], |p, v| p.junk = v.into()),
                self.choose("spam", "Suspect mail", "What it isn’t sure about waits in Maybe Junk, with the reason", &p.spam, &[("low", "Less"), ("normal", "Normal"), ("high", "More")], |p, v| p.spam = v.into()),
            ]))
            .children((!app.blocked.is_empty()).then(|| self.head("Senders that go straight to Junk")))
            .children((!app.blocked.is_empty()).then(|| {
                let mut all: Vec<&String> = app.blocked.iter().collect();
                all.sort();
                self.card(all.into_iter().map(|who| {
                    let gone = who.clone();
                    self.line(who, "", button(t, &format!("unblock-{who}"), "Allow", false).on_press(move |s: &mut App| s.unblock(&gone)))
                }).collect())
            }));
        if !placed.is_empty() {
            out = out.child(self.head("Senders you moved to a tab")).child(self.card(placed));
        }
        out
    }

    fn tidying(&self) -> El {
        let (app, t) = (self.app, self.t);
        let p = &app.prefs;
        col().w_full().gap(8.0)
            .child(self.card(vec![
                self.choose("codes", "Archive sign-in codes", "Codes last minutes, but their emails pile up", &p.codes, &[("used", "Once I copy one"), ("day", "Then, or after a day"), ("never", "Never")], |p, v| p.codes = v.into()),
                self.flips("closes", "Put away alerts that fixed themselves", "When something is back up, that alert and the ones about it being down are archived. If it breaks again, the new one stays", p.closes, |p, on| p.closes = on),
                self.flips("finds-lists", "Make checklists by itself", "When mail shows there’s one to keep: errors, appointments, bills, or a form that comes in the same shape. One you remove isn’t made again", p.finds_lists, |p, on| p.finds_lists = on),
                self.flips("expires", "Put offers away once they end", "A sale’s email is archived the day after its last day. Pinned mail stays", p.expires, |p, on| p.expires = on),
                self.flips("invites", "Clear out old invitations", "A day after an event is over, and cancelled ones once you’ve read them", p.invites, |p, on| p.invites = on),
            ]))
            .child(self.head("Daily digest"))
            .child(self.card(self.digest_lines()))
            .child(self.head("Receipts"))
            .child(self.card(vec![
                self.flips("receipts", "Save receipts as PDFs", "Receipts and invoices go in a folder by year and month, with a list of the vendor, date and amount that opens in Numbers or Excel", p.receipts, |p, on| p.receipts = on),
                self.line("Folder", &app.receipts_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(), row().gap(8.0)
                    .child(button(t, "receipts-choose", "Choose…", false).on_press(|s: &mut App, tx: &mut Tx| s.choose_receipts_dir(tx)))
                    .child(button(t, "receipts-show", "Show", false).on_press(|s: &mut App| {
                        if let Some(d) = s.receipts_dir() {
                            std::fs::create_dir_all(&d).ok();
                            std::process::Command::new("/usr/bin/open").arg(d).status().ok();
                        }
                    }))),
                {
                    let all = app.store.receipts().unwrap_or_default();
                    let n = |state: i64| all.iter().filter(|r| r.state == state).count();
                    let mut said = format!("{} saved", n(crate::receipts::SAVED));
                    if n(crate::receipts::WAITING) > 0 {
                        said += &format!(", {} to go", n(crate::receipts::WAITING));
                    }
                    if n(crate::receipts::FAILED) > 0 {
                        said += &format!(", {} didn’t work", n(crate::receipts::FAILED));
                    }
                    self.line("Earlier receipts", &format!("{said}. New ones are saved as they come"), button(t, "receipts-older", "Add Older Ones", false).on_press(|s: &mut App| s.add_older_receipts()))
                },
            ]))
    }

    fn sorting(&self) -> El {
        let (app, t) = (self.app, self.t);
        const DAYS: [(i64, &str); 4] = [(0, "Stays"), (1, "Archived after a day"), (7, "Archived after a week"), (30, "Archived after a month")];
        // One line for each: when it comes in, and when it goes.
        let picker = |key: String, said: &str, label: String| row().key(key).role("button").label(label).focusable(true).h(30.0).pl(12.0).pr(8.0).gap(6.0).items_center().radius(8.0).fill(t.field).hover(t.hover)
            .child(text(said.to_string()).font(font(13.0, 550.0)).color(t.text)).child(icon(&icons::DOWN, 12.0).color(t.soft));
        let lines = app.sorts().into_iter().map(|s| {
            let (stays, comes) = (app.stays(s), app.prefs.arrives.get(s.word()).copied());
            let (key, at) = (format!("stays-{}", s.word()), format!("arrives-{}", s.word()));
            let said = DAYS.iter().find(|(d, _)| *d == stays).map_or("Stays", |(_, l)| l);
            let (anchor, coming) = (key.clone(), at.clone());
            self.line(s.name(), "", row().gap(8.0)
                .child(crate::craft::opener(t, s, app.crafts.get(s.word()).is_some_and(|c| !c.script.is_empty())))
                .children((s != Sort::SignIns).then(|| picker(at, crate::week::hour(comes.unwrap_or(-1)), format!("{} arrive: {}", s.name(), crate::week::hour(comes.unwrap_or(-1))))
                    .on_press(move |_: &mut App, tx: &mut Tx| App::pick_hour(s.word().to_string(), s.name(), &coming, comes, tx))))
                .child(picker(key, said, format!("{}: {said}", s.name())).on_press(move |_: &mut App, tx: &mut Tx| {
                    let menu = DAYS.iter().fold(PopupMenu::new(), |m, (d, l)| m.item(PopupItem::new(format!("={d}"), *l).checked(*d == stays)));
                    tx.popup_menu(menu, anchor.as_str(), move |a: &mut App, picked, tx| {
                        if let Some(d) = picked.and_then(|p| p.strip_prefix('=')).and_then(|d| d.parse::<i64>().ok()) {
                            a.prefer(|p| {
                                p.stays.insert(s.word().into(), d);
                            }, tx);
                        }
                    });
                }))
                .children(if let Sort::Own(name) = s { Some(crate::craft::goes_away(t, name)) } else { None }))
        }).collect();
        let mut placed: Vec<(&String, &String)> = app.sorted.iter().collect();
        placed.sort();
        let placed: Vec<El> = placed.into_iter().map(|(who, w)| {
            let gone = who.clone();
            self.line(who, &format!("Always in {}", Sort::of(w).map_or("", Sort::name)), button(t, &format!("unsort-{who}"), "Forget", false).on_press(move |s: &mut App| s.sort_sender(&gone, None)))
        }).collect();
        col().w_full().gap(8.0)
            .child(text("Mail that isn’t from people sorts itself. Choose when each kind comes in, and when it goes. What waits for its hour is on Today, under See Them Now. Anything you put back stays put, and mail from people is never touched.").font(leaded(12.5, 400.0, 18.0)).color(t.soft).wrap().w_full().px(2.0).mb(4.0))
            .child(self.card(lines))
            .child(self.head("A category of your own"))
            .child(self.card(vec![crate::craft::maker(app, t)]))
            .child(self.head("Senders you sorted yourself"))
            .child(self.card(if placed.is_empty() { vec![self.line("None yet", "Press L on a message, or the category under its sender", el())] } else { placed }))
    }

    fn privacy(&self) -> El {
        let app = self.app;
        let copies = app.backups();
        let p = &app.prefs;
        col().w_full().gap(8.0)
            .child(self.card(vec![
                self.line("Lock Letters", "With Touch ID or your Mac’s password. ⌃⌘L locks it any time", {
                    let now = p.lock.clone();
                    let name = crate::lock::WHEN.iter().find(|(v, _)| *v == now).map_or("Never", |(_, n)| n);
                    button(self.t, "lock-when", name, false).on_press(|_: &mut App, tx: &mut Tx| {
                        let menu = crate::lock::WHEN.iter().fold(rune::PopupMenu::new(), |m, (v, n)| m.item(rune::PopupItem::new(if v.is_empty() { "never" } else { v }, *n)));
                        tx.popup_menu(menu, "lock-when", |s: &mut App, picked, _| {
                            if let Some(p) = picked {
                                s.choose_lock(if p == "never" { String::new() } else { p.into() });
                            }
                        });
                    })
                }),
                self.flips("pictures", "Load pictures in email", "Senders can tell when you open a message with pictures in it. Tracking pixels are always taken out, and suspected spam never loads any", p.pictures, |p, on| p.pictures = on),
                self.flips("wary", "Check links before they open", "Says so when a link goes somewhere other than it says, or to a site easily taken for one you know. Worked out on this Mac", p.wary, |p, on| p.wary = on),
                self.line("Company logos", "Fetched once from each company’s own website when its mail first comes, then kept here. Opening mail fetches nothing", self.switch("logos", "Company logos", app.has_logos(), |s, tx| s.command("logos", tx))),
                self.line("Search inside attachments", "PDFs, documents and pictures are read on this Mac, for the last two years of mail. The words stay here and the files aren’t kept", self.switch("inside", "Search inside attachments", p.inside, |s, tx| {
                    s.prefer(|p| p.inside = !p.inside, tx);
                    if s.prefs.inside {
                        s.next_inside();
                    } else {
                        s.store.drop_inside().ok();
                    }
                })),
                self.line("Find mail in Spotlight", "Senders, subjects and how each begins, for your newest 5,000 messages. Sign-in codes and suspected junk stay out. It shows there even while Letters is locked", self.switch("spotlight", "Find mail in Spotlight", p.spotlight, |s, tx| {
                    let on = !s.prefs.spotlight;
                    s.use_spotlight(on, tx);
                })),
                self.line("Your calendar", "Shown in Calendar and beside invitations. macOS asks you first, and it stays on this Mac", self.switch("calendar", "Your calendar", app.uses_calendar(), |s, _| {
                    let on = !s.uses_calendar();
                    s.use_calendar(on);
                })),
                self.line("Apple Contacts", "Shown in People and when you address a message. macOS asks you first, and they stay on this Mac", self.switch("contacts-on", "Apple Contacts", app.uses_contacts(), |s, tx| s.command("contacts-on", tx))),
                self.line("Photos from Contacts", "macOS asks you first. They stay on this Mac", self.switch("photos", "Photos from Contacts", app.has_photos(), |s, tx| s.command("photos", tx))),
            ]))
            .child(self.head("What’s kept"))
            .child(self.card(vec![self.line(
                "On this Mac",
                "Your mail is in Letters’ own folder, which only your account can open. Passwords are in the Keychain. None of it goes to Letters’ maker",
                button(self.t, "show-folder", "Show in Finder", false).on_press(|_: &mut App| {
                    if let Some(f) = crate::app::folder() {
                        std::process::Command::new("/usr/bin/open").arg(f).status().ok();
                    }
                }),
            ), self.line("Encrypt mail on this Mac", &app.encrypt_told(), if app.kept.on {
                text("On").font(font(13.0, 600.0)).color(self.t.soft)
            } else {
                button(self.t, "encrypt", "Encrypt and Reopen", false).on_press(|s: &mut App, tx: &mut Tx| s.encrypt_mail(tx))
            }), self.line("Old mail to keep here", &app.offline_told(), {
                let now = p.offline;
                let name = OFFLINE.iter().find(|(n, _)| *n == now).map_or("Only New Mail", |(_, l)| l);
                button(self.t, "offline", name, false).on_press(move |_: &mut App, tx: &mut Tx| {
                    let menu = OFFLINE.iter().fold(PopupMenu::new(), |m, (n, l)| m.item(PopupItem::new(n.to_string(), *l).checked(*n == now)));
                    tx.popup_menu(menu, "offline", |s: &mut App, picked, tx| {
                        if let Some(n) = picked.and_then(|p| p.parse().ok()) {
                            s.choose_offline(n, tx);
                        }
                    });
                })
            }),
            self.choose("offline-most", "Use at most", "Past this, how the oldest archived mail was laid out goes. Its text stays, and the rest comes back when you open it", &p.offline_most.to_string(), &[("500", "500 MB"), ("1000", "1 GB"), ("2000", "2 GB"), ("5000", "5 GB"), ("20000", "20 GB")], |p, v| p.offline_most = v.parse().unwrap_or(2000)),
            self.line("Share with your other Macs", &app.share_told(), if app.share.mine.is_some() {
                button(self.t, "share-off", "Stop Sharing", false).on_press(|s: &mut App| s.stop_sharing())
            } else if App::can_share() {
                button(self.t, "share-on", "Share", false).on_press(|s: &mut App| s.start_sharing())
            } else {
                el()
            }),
            self.line(
                "Backups",
                &copies.first().map_or_else(|| "One is made each day of your settings, rules, checklists and what the junk filter learned".to_string(), |p| format!("Settings, rules, checklists and what the junk filter learned. The last is from {}, and two weeks are kept", crate::backup::day(p))),
                if copies.is_empty() { el() } else {
                    button(self.t, "restore", "Go Back To…", false).on_press(|s: &mut App, tx: &mut Tx| {
                        let menu = s.backups().iter().enumerate().fold(rune::PopupMenu::new(), |m, (i, p)| m.item(rune::PopupItem::new(i.to_string(), crate::backup::day(p))));
                        tx.popup_menu(menu, "restore", |s: &mut App, picked, tx| {
                            let Some(path) = picked.and_then(|p| p.parse::<usize>().ok()).and_then(|i| s.backups().get(i).cloned()) else { return };
                            let said = match s.restore(&path) {
                                Ok(()) => format!("Went back to {}. How things were is kept beside it", crate::backup::day(&path)),
                                Err(e) => format!("That didn’t work, and nothing changed: {e}"),
                            };
                            s.apply_look(tx);
                            s.say(&said);
                        });
                    })
                },
            )]))
    }

    fn activity(&self) -> El {
        let (app, t) = (self.app, self.t);
        let one = |live: bool, name: &'static str| {
            let on = app.live == live;
            crate::pages::choice(t, if live { "live-on" } else { "live-off" }.into(), "radio", name.into(), name, on)
                .on_press(move |s: &mut App| {
                    s.live = live;
                    s.activity = s.store.logged().unwrap_or_default();
                })
        };
        let top = row().child(crate::pages::choices(t, vec![one(false, "What Moved"), one(true, "Live Server Activity")]));
        let body = col().w_full().gap(12.0).child(top);
        let (mine, all) = (app.done_today(true).len(), app.done_today(false).len());
        let body = body.children((!app.live && all > 0).then(|| row().child(button(t, "undo-today", "Undo Today…", false).on_press(move |_: &mut App, tx: &mut Tx| {
            let mut menu = PopupMenu::new();
            if mine > 0 {
                menu = menu.item(PopupItem::new("mine", format!("Undo What You Did Today ({mine})")));
            }
            if all > mine {
                menu = menu.item(PopupItem::new("all", format!("Undo Everything Today, Rules Too ({all})")));
            }
            tx.popup_menu(menu, "undo-today", |s: &mut App, picked, _| {
                if let Some(p) = picked {
                    s.undo_today(p == "mine");
                }
            });
        }))));
        if app.live { body.child(self.live()) } else { body.children(self.misses()).child(crate::pages::activity(app, t, self.hair)) }
    }

    /// Where Letters guessed wrong, and a way to hand that on.
    fn misses(&self) -> Option<El> {
        let n = self.app.store.misses().map_or(0, |m| m.len());
        (n > 0).then(|| self.card(vec![self.line(
            &format!("You’ve corrected Letters {}", if n == 1 { "once".into() } else { format!("{n} times") }),
            "Mail you brought back, junk it missed, and categories you changed. The list has senders and subjects, and stays on this Mac",
            button(self.t, "copy-misses", "Copy List", false).on_press(|s: &mut App, tx: &mut Tx| {
                let told = s.misses_told();
                tx.copy(&told);
                s.say("Copied what you’ve corrected");
            }),
        )]))
    }

    /// What's being said to each mail server, as it happens.
    fn live(&self) -> El {
        let (app, t) = (self.app, self.t);
        let now = crate::wire::clock();
        let lasted = |ms: i64| match ms {
            ..1000 => format!("{ms} ms"),
            1000..60_000 => format!("{:.1} s", ms as f64 / 1000.0),
            _ => format!("{} min", ms / 60_000),
        };
        let lines = crate::wire::all().into_iter().take(150).map(|e| {
            let at = rune::LocalTime::at(e.at);
            let (end, color, said) = match &e.done {
                None => (lasted(now - e.at), t.accent, "Now".to_string()),
                Some(d) => (lasted(d.took), if d.ok { t.soft } else { t.danger }, d.said.clone()),
            };
            let bad = e.done.as_ref().is_some_and(|d| !d.ok);
            col().key(format!("wire-{}", e.n)).w_full().px(16.0).py(8.0).gap(1.0)
                .child(row().w_full().gap(10.0).items_center()
                    .child(text(format!("{:02}:{:02}:{:02}", at.hour, at.minute, at.second)).font(font(12.0, 400.0)).color(t.soft).w(58.0))
                    .child(text(e.what.clone()).font(font(13.0, 600.0)).color(if bad { t.danger } else { t.text }).truncate().grow(1.0).min_w(0.0))
                    .child(text(app.short(&e.account)).font(font(12.0, 400.0)).color(t.soft))
                    .child(text(end).font(font(12.0, 600.0)).color(color)))
                .child(text(format!("{}  →  {said}", e.line)).font(font(11.5, 400.0).mono()).color(t.soft).truncate().selectable(true).w_full().pl(68.0))
        });
        let lines: Vec<El> = lines.collect();
        col().w_full().gap(8.0)
            .child(crate::well::view(app, t, |l| self.card(l)))
            .child(row().w_full().items_center().mt(8.0)
                .child(self.head("Latest").mt(0.0).grow(1.0))
                .child(button(t, "check-now", "Check Now", false).on_press(|s: &mut App| s.check()))
                .child(button(t, "copy-live", "Copy", false).ml(8.0).on_press(|s: &mut App, tx: &mut Tx| {
                    let all: Vec<String> = crate::wire::all().iter().rev().map(|e| format!("{} {} {} | {}", e.at, e.account, e.line, e.done.as_ref().map_or("…".into(), |d| format!("{} ms, {}", d.took, d.said)))).collect();
                    tx.copy(&all.join("\n"));
                    s.say("Copied the server activity");
                })))
            .child(if lines.is_empty() { text("Nothing yet").font(font(13.0, 400.0)).color(t.soft) } else { self.card(lines) })
            .child(text("Kept in memory until you quit. Passwords are never in it.").font(font(12.5, 400.0)).color(t.soft).pl(2.0))
    }

    /// Who answers, and what they're asked for.
    fn claude(&self) -> El {
        use crate::own::Who;
        let app = self.app;
        let p = &app.prefs;
        let (daily, who) = (app.daily_brief(), app.who());
        let note = |s: &str| text(s.to_string()).font(leaded(12.5, 400.0, 18.0)).color(self.t.soft).wrap().w_full().px(2.0).mt(4.0);
        let mut body = col().w_full().gap(8.0).child(self.card(vec![
            self.choose("thinker", "Who answers", "For briefs, summaries, drafts and questions about your mail", &p.thinker, &[("claude", "Claude"), ("mac", "This Mac"), ("own", "Another")], |p, v| p.thinker = v.into()),
        ]));
        if self.find.is_none() {
            body = match who {
                Who::Claude if app.here.claude => body.child(note("Claude Code on this Mac, signed in with your own account. It counts toward your Claude usage.")),
                Who::Claude => body
                    .child(note("Claude needs Claude Code on this Mac, signed in with your own account, and counts toward your Claude usage. It isn’t here yet. The other two don’t need it."))
                    .child(row().mt(4.0).child(button(self.t, "get-claude", "About Claude Code", false).on_press(|_: &mut App, tx: &mut Tx| { tx.open_url("https://claude.com/claude-code").ok(); }))),
                Who::Mac => body.child(note("The model that comes with Apple Intelligence, on macOS 26 or later. It’s free and nothing leaves this Mac. It reads less at a time and misses more than the others, so check what matters.")),
                Who::Own => body.child(self.own()),
            };
        }
        if app.can_ask() {
            let mut lines = vec![
                self.line("Make a brief each morning", "What’s waiting, what’s coming up and what could go", self.switch("daily-brief", "Make a brief each morning", daily, move |s, _| {
                    s.store.set_setting("daily brief", if daily { "off" } else { "on" }).ok();
                })),
                self.flips("each-brief", "One for each mailbox", "Instead of one for all of them", p.each_brief, |p, on| p.each_brief = on),
                self.choose("hour", "Make it at", "", &p.hour.to_string(), &[("5", "5 AM"), ("6", "6 AM"), ("7", "7 AM"), ("8", "8 AM"), ("9", "9 AM")], |p, v| p.hour = v.parse().unwrap_or(6)),
                self.flips("follows", "Draft follow-ups by itself", "When nobody has answered by the day you chose. They wait in Drafts", p.follows, |p, on| p.follows = on),
            ];
            if who != Who::Mac {
                lines.push(self.flips("gist-here", "Sum up conversations on this Mac", "With the model that comes with Apple Intelligence, even when another answers the rest", p.gist_here, |p, on| p.gist_here = on));
            }
            if who == Who::Claude {
                lines.push(self.choose("model", "Model", "A larger one is better and uses more", &p.model, &[("haiku", "Haiku"), ("sonnet", "Sonnet"), ("opus", "Opus")], |p, v| p.model = v.into()));
            }
            body = body.child(self.head("What it does")).child(self.card(lines))
                .child(note("Whoever answers gets no tools, so it can’t send, delete or look anywhere else. AI Activity has every question, word for word."));
        } else if who == Who::Claude {
            body = body.child(self.card(vec![self.flips("gist-mac", "Sum up conversations on this Mac", "With the model that comes with Apple Intelligence, if this Mac has it. It’s free and nothing leaves the Mac", p.gist_here, |p, on| p.gist_here = on)]));
        }
        body.child(row().mt(4.0).child(button(self.t, "see-ai", "See AI Activity", false).on_press(|s: &mut App, tx: &mut Tx| {
            s.command("ai", tx);
            tx.focus_window("main");
        })))
    }

    /// Where a model of one's own is, and which one.
    fn own(&self) -> El {
        let (app, t) = (self.app, self.t);
        let (found, at, key) = &app.own;
        let p = &app.prefs;
        let there = crate::own::place(&p.own_at);
        let boxed = |inside: El| row().w_full().h(34.0).px(10.0).items_center().radius(8.0).fill(t.field).child(inside.single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(Align::Center).on_submit(|s: &mut App, tx: &mut Tx| s.find_models(tx)));
        let name = |s: &str| text(s.to_string()).font(font(13.5, 550.0)).color(t.text);
        let form = col().w_full().px(16.0).py(14.0).gap(8.0)
            .child(name("Its address"))
            .child(boxed(text_input(at, font(13.5, 400.0)).key("own-at").label("Its address").test_id(crate::shy::PICTURE).placeholder("Empty looks on this Mac. Or mini.local:11434", t.faint).on_edit(|s: &mut App| &mut s.own.1)))
            .child(name("Its key, if it needs one").mt(4.0))
            .child(boxed(text_input(key, font(13.5, 400.0)).key("own-key").label("Its key").test_id(crate::shy::PICTURE).placeholder(if p.own_key { "Kept in your Keychain. Type here to change it" } else { "Models at home don’t" }, t.faint).on_edit(|s: &mut App| &mut s.own.2)))
            .child(row().w_full().mt(4.0).gap(10.0).items_center()
                .child(button(t, "own-find", if found.busy { "Looking…" } else { "Find Models" }, p.own_model.is_empty()).on_press(|s: &mut App, tx: &mut Tx| s.find_models(tx)))
                .children((!found.models.is_empty()).then(|| button(t, "own-pick", if p.own_model.is_empty() { "Choose a Model…" } else { "Change Model…" }, false).on_press(|s: &mut App, tx: &mut Tx| s.pick_model("own-pick", tx)))));
        let told = if let Some(why) = &found.trouble {
            Some((why.clone(), t.danger))
        } else if p.own_model.is_empty() {
            (!found.models.is_empty()).then(|| (format!("Found {}. Choose one.", crate::app::plural(found.models.len(), "model")), t.text))
        } else {
            there.as_ref().map(|w| (format!("{} on {} answers now.", p.own_model, w.told()), t.text))
        };
        let form = form.children(told.map(|(s, c)| text(s).key("own-told").role("status").font(leaded(13.0, 500.0, 19.0)).color(c).wrap().w_full()));
        let where_to = match &there {
            Some(w) if w.is_here() => "Your mail stays on this Mac.".to_string(),
            Some(w) if w.is_home() => format!("What Letters asks goes to {} on your own network, and isn’t encrypted on the way.", w.told()),
            Some(w) => format!("What Letters asks, with parts of your mail, goes to {}. How they keep it is between you and them.", w.told()),
            None => "Ollama, LM Studio and llama.cpp work, on this Mac or another at home. So does any service that’s asked the way OpenAI’s is.".into(),
        };
        col().w_full().gap(8.0).child(col().w_full().clip_rounded(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).child(form))
            .child(text(where_to).font(leaded(12.5, 400.0, 18.0)).color(t.soft).wrap().w_full().px(2.0))
    }

    fn keys(&self) -> El {
        let t = self.t;
        let (letters, menus) = crate::keys::lines(self.app, t);
        let head = |name: &str| text(name.to_string()).role("heading").font(font(14.0, 700.0)).color(t.text).pt(6.0);
        let changed = !self.app.prefs.keys.is_empty() || !self.app.prefs.menu_keys.is_empty();
        col().w_full().gap(10.0)
            .child(text("Press a key here to change it. One that’s taken swaps, so nothing is left without one.").font(leaded(13.0, 400.0, 19.0)).color(t.soft).wrap().w_full().px(2.0))
            .child(head("While You Read and Sort")).child(self.card(letters))
            .child(head("In the Menus")).child(self.card(menus))
            .child(row().gap(8.0).child(crate::keys::add(self.app, t))
                .children(changed.then(|| crate::pages::button(t, "keys-usual", "All Back to the Usual", false).on_press(|s: &mut App, tx: &mut Tx| { s.prefer(|p| { p.keys.clear(); p.menu_keys.clear(); }, tx); s.menus = u64::MAX; }))))
            .child(head("The Rest"))
            .child(self.card(KEYS.iter().filter(|(what, _)| !crate::keys::LETTERS.iter().any(|(_, w)| w == what)).filter(|(what, _)| self.app.here.covers(what)).map(|(what, keys)| {
            row().w_full().px(16.0).h(36.0).gap(16.0).items_center()
                .child(text(*what).font(font(13.0, 450.0)).color(t.text).grow(1.0))
                .child(text(*keys).font(font(12.5, 600.0)).color(t.soft))
        }).collect()))
    }
}

impl App {
    /// Turns to a part of Settings.
    pub fn turn_pane(&mut self, pane: Pane, tx: &mut Tx) {
        tx.animated();
        self.pane = pane;
        self.editing = None;
        self.bench = None;
        self.setting_find.clear();
        if pane == Pane::Text {
            self.open_sheet();
        }
        tx.scroll_to_instant("settings-body", 0.0, 0.0);
    }
}

/// Keeps what was typed.
fn save(s: &mut App, tx: &mut Tx) {
    if let Some((key, e)) = s.editing.take() {
        s.store.set_setting(&key, e.text.trim()).ok();
        tx.blur();
    }
}


/// Draws the live activity again when there's more of it, and each second while something's going on.
pub fn poll(s: &mut App, clock: f64, _: &mut Tx) -> bool {
    if crate::craft::poll(s, clock) {
        return true;
    }
    if s.pane != Pane::Activity || !s.live {
        return false;
    }
    let now = (crate::wire::turn(), clock as u64);
    std::mem::replace(&mut s.wired, now) != now
}
