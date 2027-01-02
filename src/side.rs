//! The left side: home, the inbox with each account under it, places for mail, folders, tools and lists.

use rune::{Color, El, Icon, PointerPress, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::Kit;
use rune_kit::ScrollBar as _;

use crate::app::{App, Page, Shelf, Status};
use crate::piles::Pile;
use crate::provider::Kind;
use crate::sorts::Sort;
use crate::sync::Job;
use crate::theme::{Theme, font, icons};
use crate::ui::{BAR_H, account_menu, command, icon_button, list_icon, pick_for_account, pick_for_box, side_row, status};

/// One for each account, told apart in light and dark.
const COLORS: [u32; 12] = [0x3B82F6, 0xF97316, 0x10B981, 0xA855F7, 0xEC4899, 0xEAB308, 0x14B8A6, 0xEF4444, 0x6366F1, 0x84CC16, 0x92400E, 0x64748B];

/// With more mailboxes than this, the ones with nothing new fold away, unless they've all been asked for.
const MANY: usize = 5;
const QUIET: &str = "quiet-accounts";

const NAMES: [&str; 12] = ["Blue", "Orange", "Green", "Purple", "Pink", "Yellow", "Teal", "Red", "Indigo", "Lime", "Brown", "Gray"];

impl App {
    /// The color an account's mail is marked with: the one picked for it, or the next in line.
    pub fn color_of(&self, account: &str) -> Color {
        let own = self.colors.get(account).copied();
        let i = own.unwrap_or_else(|| self.accounts.iter().position(|a| a.email == account).unwrap_or(0));
        Color::srgb(COLORS[i % COLORS.len()])
    }

    pub fn set_color(&mut self, account: &str, n: usize) {
        self.colors.insert(account.into(), n % COLORS.len());
        self.store.set_setting("colors", &serde_json::to_string(&self.colors).unwrap_or_default()).ok();
    }

    /// What a shelf that's wider than the inbox lists.
    pub fn on_shelf(&self) -> Vec<crate::store::Mail> {
        let threads = match self.shelf {
            Shelf::Pins => self.pins.clone(),
            Shelf::Sent => {
                let mut mine: Vec<String> = self.accounts.iter().flat_map(|a| [a.email.clone(), a.login.clone()].into_iter().chain(self.aliases(&a.email))).map(|a| a.to_lowercase()).collect();
                mine.dedup();
                self.store.sent_by(&mine, 400).unwrap_or_default()
            }
            Shelf::Archive => self.store.put_away(500).unwrap_or_default(),
            Shelf::Group => self.people.circles.get(self.people.open).map(|c| self.store.from_any(&c.who, 400).unwrap_or_default()).unwrap_or_default(),
            _ => return Vec::new(),
        };
        self.store.threads(&threads).unwrap_or_default()
    }

    /// Lists what's been sent, and gets what was sent somewhere else.
    pub fn open_sent(&mut self, tx: &mut Tx) {
        self.shelve(Shelf::Sent, tx);
        for a in self.accounts.iter().filter(|a| a.can_tell()) {
            // The others have no word for it, and find it by who it's from.
            a.tell(Job::Find(if a.kind == Kind::Google { "in:sent newer_than:1y".into() } else { a.email.clone() }));
        }
    }

    fn fold_side(&mut self, part: &str, tx: &mut Tx) {
        let shut = self.prefs.shut.iter().any(|p| p == part);
        self.prefer(|p| if shut { p.shut.retain(|x| x != part) } else { p.shut.push(part.into()) }, tx);
    }
}

pub fn color_menu(app: &App, account: &str) -> PopupMenu {
    let now = app.color_of(account);
    NAMES.iter().enumerate().fold(PopupMenu::new(), |m, (i, name)| m.item(PopupItem::new(format!("color {i}"), *name).checked(Color::srgb(COLORS[i]) == now)))
}

/// The arrow that shuts a part of the sidebar or opens it.
fn arrow(t: &Theme, part: &'static str, name: &str, open: bool) -> El {
    el().key(format!("fold-{part}")).role("button").expanded(open).label(name.to_string()).focusable(true).size(18.0, 30.0).center().radius(5.0).hover(t.hover)
        .child(icon(if open { &icons::DOWN } else { &icons::CHEVRON }, 12.0).color(t.faint))
        .on_press(move |s: &mut App, tx: &mut Tx| s.fold_side(part, tx))
}

fn place(t: &Theme, id: &'static str, glyph: &'static Icon, name: &str, count: usize, on: bool) -> El {
    row().w_full().pl(18.0).child(side_row(t, id, glyph, name, count, on).on_press(command(id)))
}

/// A heading over a part that can be shut.
fn heading(app: &App, t: &Theme, part: &'static str, name: &str, end: Option<El>) -> El {
    let open = !app.prefs.shut.iter().any(|p| p == part);
    row().w_full().h(28.0).mt(12.0).pr(2.0).items_center()
        .child(arrow(t, part, name, open))
        .child(text(name.to_string()).role("heading").font(font(12.0, 600.0)).color(t.soft).pl(8.0).grow(1.0))
        .children(end)
}

/// A heading someone put in. Right-clicking moves it or takes it away.
fn own_heading(t: &Theme, word: &'static str, name: &str) -> El {
    let id = format!("={name}");
    row().key(format!("head-{name}")).w_full().h(26.0).mt(8.0).pl(26.0).items_center()
        .child(text(name.to_string()).role("heading").font(font(11.5, 650.0)).color(t.soft).truncate())
        .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
            let id = id.clone();
            let menu = PopupMenu::new().item(PopupItem::new("up", "Move Up")).item(PopupItem::new("down", "Move Down")).separator().item(PopupItem::new("drop", "Remove This Heading"));
            tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
                Some("drop") => s.show_mine(word, &id, false, tx),
                Some(way) => s.nudge_mine(word, &id, way == "up", tx),
                None => {}
            });
        })
}

/// An account under the inbox, with its color.
fn account(app: &App, t: &Theme, email: &str, count: usize, denied: bool, about: String) -> El {
    let on = app.only.as_deref() == Some(email) && app.sender.is_none() && app.shelf == Shelf::Inbox && app.page == Page::Read;
    let (pick, menu) = (email.to_string(), email.to_string());
    let color = app.color_of(email);
    let e = row().key(format!("account-{email}")).role("button").label(if count > 0 { format!("{email}, {count}") } else { email.to_string() }).focusable(true).help(about)
        .w_full().h(28.0).pl(12.0).pr(10.0).gap(10.0).items_center().radius(7.0)
        .child(el().size(9.0, 9.0).radius(4.5).fill(color))
        .child(text(email.to_string()).font(font(12.5, if on { 600.0 } else { 400.0 })).color(if on { t.accent } else { t.text }).truncate().grow(1.0).min_w(0.0))
        .children(denied.then(|| el().size(7.0, 7.0).radius(3.5).fill(t.danger)))
        .children((count > 0).then(|| crate::scene::rolling(count, font(12.0, 400.0), if on { t.accent } else { t.soft })))
        .on_press(move |s: &mut App, tx: &mut Tx| s.choose(Some(pick.clone()), tx))
        .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| {
            let email = menu.clone();
            let menu = account_menu(s, &email);
            s.popup("menu-account", menu, at, tx, move |s: &mut App, picked, tx| pick_for_account(s, &email, picked, tx));
        });
    let e = if on { crate::ui::behind(e.current(rune::Current::Page), "side", t.accent.alpha(if t.dark { 0.18 } else { 0.11 }), 7.0) } else { e.hover(t.hover) };
    row().w_full().pl(30.0).child(e)
}

/// A folder in Junk, with its color.
fn mess(app: &App, t: &Theme, m: crate::mess::Mess, n: usize) -> El {
    let on = app.mess == Some(m) && app.shelf == Shelf::Junk && app.page == Page::Read;
    let e = row().key(format!("mess-{}", m.word())).role("button").label(format!("{}, {n}", m.name())).focusable(true)
        .w_full().h(28.0).pl(12.0).pr(10.0).gap(10.0).items_center().radius(7.0)
        .child(el().size(9.0, 9.0).radius(3.0).fill(crate::mess::Kind::Mess(m).color(t)))
        .child(text(m.name()).font(font(12.5, if on { 600.0 } else { 400.0 })).color(if on { t.accent } else { t.text }).truncate().grow(1.0).min_w(0.0))
        .child(text(n.to_string()).font(font(12.0, 400.0)).color(if on { t.accent } else { t.soft }))
        .on_press(move |s: &mut App, tx: &mut Tx| s.open_mess(Some(m), tx));
    let e = if on { crate::ui::behind(e.current(rune::Current::Page), "side", t.accent.alpha(if t.dark { 0.18 } else { 0.11 }), 7.0) } else { e.hover(t.hover) };
    row().w_full().pl(30.0).child(e)
}

pub fn sidebar(app: &App, t: &Theme, kit: &Kit, lights: f32, hair: f32) -> El {
    if app.wiggle.is_some() {
        return crate::shape::wiggling(app, t, kit, lights, hair);
    }
    if app.prefs.side_show == "icons" && app.pull_wide.is_none() || crate::shape::side_w(app) < 100.0 {
        return crate::shape::rail(app, t, kit, lights, hair);
    }
    let top = row().w_full().h(BAR_H).items_center().pl(if lights > 0.0 { lights + 8.0 } else { 18.0 }).window_drag()
        .children((lights <= 0.0).then(|| text("Letters").font(font(15.0, 700.0)).color(t.text)))
        .child(el().grow(1.0))
        .child(icon_button(t, "write", "New Message (C)", &icons::WRITE))
        .pr(10.0);
    let open = |part: &str| !app.prefs.shut.iter().any(|p| p == part);
    let listing = app.page == Page::Read;
    let on = |s: Shelf| listing && app.shelf == s;
    // Every row someone can move or hide, in the order they like.
    let in_order = |word: &'static str, have: Vec<(&'static str, Vec<El>)>| {
        let heads: Vec<String> = app.kept_way(word).map(|w| w.order.iter().filter(|o| crate::mine::heading_of(o).is_some()).cloned().collect()).unwrap_or_default();
        let mut have: Vec<(&str, Vec<El>)> = have;
        have.extend(heads.iter().map(|h| (h.as_str(), vec![own_heading(t, word, crate::mine::heading_of(h).unwrap_or_default())])));
        app.arranged(word, have).into_iter().flatten().collect::<Vec<El>>()
    };
    let can_move = |word: &'static str, id: &'static str, e: El| (id, vec![e.on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.side_menu(word, id, at, tx))
        // Held down, it all wiggles, to be dragged into order.
        .long_press_delay(crate::shape::HOLD).on_long_press_drag(|s: &mut App, d: &mut rune::Drag, tx: &mut Tx| if matches!(d.phase, rune::Phase::Down) { s.start_wiggle(tx) })]);
    let shows = |n: usize| if app.prefs.side_counts { n } else { 0 };

    let (every, each) = app.counts();
    // Only what's unread, for those who count that.
    let unread = (app.prefs.count_as.get("inbox").map(String::as_str) == Some("unread")).then(|| {
        let now = crate::app::now();
        let mut n: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for m in app.mail.iter().filter(|m| !m.seen && app.shows(None, &m.account) && !app.is_aside(m, now)) {
            *n.entry(m.account.as_str()).or_default() += 1;
        }
        n
    });
    let new_in = |f: &dyn Fn(&crate::store::Mail) -> bool| app.mail.iter().filter(|m| !m.seen && f(m)).map(|m| m.thread).collect::<std::collections::HashSet<_>>().len();
    let whole = app.sender.is_none() && app.only.is_none() && app.sort.is_none() && on(Shelf::Inbox);
    let inbox = side_row(t, "all-senders", &icons::INBOX, if app.accounts.iter().filter(|a| app.shows(None, &a.email)).count() > 1 { "All Inboxes" } else { "Inbox" }, app.side_count("inbox", every, || unread.iter().flat_map(|u| u.values()).sum()), whole)
        .on_press(|s: &mut App, tx: &mut Tx| s.choose(None, tx))
        .on_secondary_press(|s: &mut App, at: PointerPress, tx: &mut Tx| {
            let menu = crate::ui::whole_menu(s);
            s.popup("menu-account", menu, at, tx, |s: &mut App, picked, tx| pick_for_box(s, None, picked, tx));
        });
    let mut mail = vec![can_move("side", "today", place(t, "today", &icons::SUN, "Today", 0, matches!(app.page, Page::Today | Page::Pass)))];
    let mut boxes: Vec<El> = vec![
        row().w_full().child(arrow(t, "inbox", "Accounts", open("inbox"))).child(col().grow(1.0).flex_basis(0.0).min_w(0.0).child(inbox)),
    ];
    if open("inbox") {
        // With many, the ones with nothing new fold away.
        let shown: Vec<_> = app.arranged("mailboxes", app.accounts.iter().filter(|a| app.shows(None, &a.email)).map(|a| (a.email.as_str(), a)).collect());
        let quiet = |a: &&&crate::app::Account| each.get(a.email.as_str()).copied().unwrap_or_default() == 0 && a.status != Status::Denied && app.only.as_deref() != Some(a.email.as_str());
        let hidden: Vec<_> = if shown.len() > MANY { shown.iter().filter(quiet).collect() } else { Vec::new() };
        let whole_list = app.prefs.shut.iter().any(|p| p == QUIET);
        let more = (hidden.len() > 1).then(|| {
            let n = hidden.len();
            let name = if whole_list { "Show Fewer".to_string() } else { format!("{n} More") };
            row().w_full().pl(30.0).child(row().key("quiet-accounts").role("button").expanded(whole_list).label(if whole_list { name.clone() } else { format!("{n} more mailboxes, with nothing new") }).focusable(true).w_full().h(28.0).pl(12.0).pr(10.0).gap(8.0).items_center().radius(7.0).hover(t.hover)
                .children((!whole_list).then(|| row().children(hidden.iter().take(4).enumerate().map(|(i, a)| el().size(9.0, 9.0).radius(4.5).ml(if i == 0 { 0.0 } else { -3.0 }).fill(app.color_of(&a.email)).border(1.0, t.side)))))
                .child(text(name).font(font(12.5, 500.0)).color(t.soft))
                .on_press(|s: &mut App, tx: &mut Tx| s.fold_side(QUIET, tx)))
        });
        let fold = more.is_some() && !whole_list;
        boxes.extend(shown.iter().filter(|a| !fold || !quiet(a)).map(|a| {
            let about = match &a.status {
                Status::Denied => format!("{} needs signing in again", a.email),
                Status::Offline(why) => format!("{}: {why}", a.email),
                _ => format!("{}, {}", a.email, a.kind.web()),
            };
            account(app, t, &a.email, app.side_count("inbox", each.get(a.email.as_str()).copied().unwrap_or_default(), || unread.as_ref().and_then(|u| u.get(a.email.as_str()).copied()).unwrap_or_default()), a.status == Status::Denied, about)
        }));
        boxes.extend(more);
    }
    mail.push(("inbox", boxes));
    let callers = app.callers(None).len();
    if callers > 0 || app.page == Page::Gate || on(Shelf::Door) {
        mail.push(can_move("side", "gate", place(t, "gate", &icons::PEOPLE, "Who Gets In", callers, app.page == Page::Gate || on(Shelf::Door))));
    }
    mail.push(("-1", vec![el().w_full().h(12.0)]));
    mail.push(can_move("side", "pins", place(t, "pins", &icons::PIN, "Pins", app.side_count("pins", app.pins.len(), || new_in(&|m| app.pins.contains(&m.thread))), on(Shelf::Pins))));
    for (shelf, id, glyph, name, n) in [
        (Shelf::Later, "show-later", &icons::REPLY, "Reply Later", app.in_pile(Pile::Later)),
        (Shelf::Aside, "show-aside", &icons::BOX, "Set Aside", app.in_pile(Pile::Aside)),
        (Shelf::Snoozed, "snoozed", &icons::CLOCK, "Snoozed", app.snoozed()),
    ] {
        if n > 0 || app.shelf == shelf {
            mail.push(can_move("side", id, place(t, id, glyph, name, app.side_count(id, n, || new_in(&|m| match shelf { Shelf::Later => app.pile_of(m) == Some(Pile::Later), Shelf::Aside => app.pile_of(m) == Some(Pile::Aside), _ => app.is_asleep(m.thread, crate::app::now()) })), on(shelf))));
        }
    }
    mail.push(can_move("side", "agenda", place(t, "agenda", &icons::CALENDAR, "Calendar", 0, app.page == Page::Agenda).radius(7.0).fill(if app.agenda.held { t.accent.alpha(0.18) } else { Color::TRANSPARENT })
        .on_payload_hover(|s: &mut App, h: &rune::PayloadHover, _: &mut Tx| s.agenda.held = h.over())
        .on_payload_drop_as(|s: &mut App, d: &crate::diary::Dragged, _, tx: &mut Tx| s.plan_mail(d.0, None, tx))));
    mail.push(can_move("side", "drafts", place(t, "drafts", &icons::DRAFT, "Drafts", shows(app.drafts.len() + app.scheduled.len()), app.page == Page::Drafts)));
    mail.push(can_move("side", "sent", place(t, "sent", &icons::SENT, "Sent", 0, on(Shelf::Sent))));
    let trash = app.page == Page::Room && app.room.tab == crate::room::Tab::Trash;
    mail.push(can_move("side", "trash", place(t, "trash", &icons::TRASH, "Trash", 0, trash)));

    let mut folders = vec![heading(app, t, "folders", "Folders", None)];
    if open("folders") {
        let mut have = Vec::new();
        have.push(can_move("side-folders", "folders", place(t, "folders", &icons::BOX, "All Folders", 0, app.page == Page::Places)));
        have.push(can_move("side-folders", "kept", place(t, "kept", &icons::ARCHIVE, "Archive", 0, on(Shelf::Archive))));
        let bundled = if app.digest.is_empty() { 0 } else { app.mail.iter().filter(|m| app.is_digested(&m.address)).count() };
        if bundled > 0 || app.shelf == Shelf::Digest {
            have.push(can_move("side-folders", "digest", place(t, "digest", &icons::NEWS, "Digest", app.side_count("digest", bundled, || new_in(&|m| app.is_digested(&m.address))), on(Shelf::Digest))));
        }
        // Its folders, once there's more than one kind in it.
        let messes: Vec<_> = crate::mess::Mess::EACH.into_iter().zip(app.mess_counts).filter(|(m, n)| *m != crate::mess::Mess::Blocked && (*n > 0 || app.mess == Some(*m))).collect();
        let junk = side_row(t, "junk", &icons::BIN, "Junk", app.side_count("junk", app.junk_count, || app.junk.iter().filter(|m| !m.seen).count()), on(Shelf::Junk) && app.mess.is_none()).on_press(command("junk"))
            .on_secondary_press(|s: &mut App, at: PointerPress, tx: &mut Tx| s.side_menu("side-folders", "junk", at, tx));
        if messes.len() > 1 {
            let mut those = vec![row().w_full().child(arrow(t, "junk", "Folders in Junk", open("junk"))).child(col().grow(1.0).flex_basis(0.0).min_w(0.0).child(junk))];
            if open("junk") {
                those.extend(messes.into_iter().map(|(m, n)| mess(app, t, m, n)));
            }
            have.push(("junk", those));
        } else {
            have.push(("junk", vec![row().w_full().pl(18.0).child(junk)]));
        }
        let blocked = app.mess_counts[crate::mess::Mess::EACH.iter().position(|m| *m == crate::mess::Mess::Blocked).unwrap_or(0)];
        if blocked > 0 || app.mess == Some(crate::mess::Mess::Blocked) {
            have.push(can_move("side-folders", "blocked", place(t, "blocked", &icons::BLOCK, "Blocked", app.side_count("blocked", blocked, || app.junk.iter().filter(|m| !m.seen && app.is_turned_away(&m.address)).count()), on(Shelf::Junk) && app.mess == Some(crate::mess::Mess::Blocked))));
        }
        let suspected = app.suspected();
        if suspected > 0 || app.shelf == Shelf::Suspects {
            have.push(can_move("side-folders", "suspects", place(t, "suspects", &icons::SHIELD, "Maybe Junk", app.side_count("suspects", suspected, || new_in(&|m| app.suspects.contains_key(&m.id))), on(Shelf::Suspects))));
        }
        have.push(("own", app.own_sorts.iter().filter_map(|n| Sort::of(n)).map(|k| {
            let n = app.mail.iter().filter(|m| app.sort_of(m) == Some(k)).count();
            row().w_full().pl(18.0).child(side_row(t, &format!("own-{}", k.word()), &icons::TAG, k.name(), shows(n), app.sort == Some(k) && listing)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.turn_to(Page::Read, tx);
                    s.show_sort(k, tx);
                })
                .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
                    tx.popup_menu(PopupMenu::new().item(PopupItem::new("drop", "Remove This Category")), at, move |s: &mut App, picked, _| {
                        if picked.is_some() {
                            s.drop_sort(k.name());
                        }
                    });
                }))
        }).collect()));
        folders.extend(in_order("side-folders", have));
    }

    let mut searches = Vec::new();
    if !app.searches.is_empty() {
        searches.push(heading(app, t, "searches", "Searches", None));
        if open("searches") {
            searches.extend(crate::seek::side(app, t));
        }
    }

    let mut people = Vec::new();
    if !app.people.circles.is_empty() {
        people.push(heading(app, t, "people", "People", Some(icon_button(t, "folk-add", "Groups and People", &icons::ADD).size(28.0, 26.0).on_press(command("folk")))));
        if open("people") {
            people.extend(app.people.circles.iter().enumerate().map(|(i, c)| {
                let n = app.mail.iter().filter(|m| c.has(&m.address)).count();
                row().w_full().pl(18.0).child(side_row(t, &format!("group-{i}"), &icons::PEOPLE, &c.name, shows(n), on(Shelf::Group) && app.people.open == i).on_press(move |s: &mut App, tx: &mut Tx| s.open_circle(i, tx)))
            }));
        }
    }

    let mut lists = vec![heading(app, t, "lists", "Checklists", Some(icon_button(t, "new-list", "New Checklist", &icons::ADD).size(28.0, 26.0)))];
    if open("lists") {
        lists.extend(app.lists.iter().map(|l| {
            let n = l.n;
            row().w_full().pl(18.0).child(side_row(t, &format!("list-{n}"), list_icon(l), &l.name, shows(app.left_on(n)), app.page == Page::Tasks && app.list_open == n)
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_list(n, tx))
                .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
                    let menu = PopupMenu::new().item(PopupItem::new("change", "Change This Checklist…")).separator().item(PopupItem::new("drop", "Remove This Checklist"));
                    tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
                        Some("change") => {
                            if let Some(l) = s.lists.iter().find(|l| l.n == n).cloned() {
                                s.edit_list(l, tx);
                            }
                        }
                        Some(_) => s.drop_list(n, tx),
                        None => {}
                    });
                }))
        }));
    }

    let mut tools = vec![heading(app, t, "tools", "Tools", None)];
    if open("tools") {
        let mut have = Vec::new();
        have.push(can_move("side-tools", "feeds", place(t, "feeds", &icons::FEED, "Feeds", app.side_count("feeds", app.feeds.new, || app.feeds.new), app.page == Page::Feeds)));
        have.push(can_move("side-tools", "files", place(t, "files", &icons::CLIP, "Files and Links", 0, app.page == Page::Files)));
        have.push(can_move("side-tools", "money", place(t, "money", &icons::MONEY, "Money and Home", 0, matches!(app.page, Page::Subs | Page::Purse))));
        have.push(can_move("side-tools", "privacy", place(t, "privacy", &icons::SHIELD, "Privacy", 0, app.page == Page::Guard)));
        if app.here.tools {
            have.push(can_move("side-tools", "dev", place(t, "dev", &icons::BUG, "Developer", 0, app.page == Page::Dev)));
        }
        have.push(can_move("side-tools", "trips", place(t, "trips", &icons::PLANE, "Trips", 0, app.page == Page::Trips)));
        have.push(can_move("side-tools", "projects", place(t, "projects", &icons::LIST, "Projects", 0, app.page == Page::Plans)));
        have.push(can_move("side-tools", "folk", place(t, "folk", &icons::PERSON, "People", 0, app.page == Page::Folk)));
        have.push(can_move("side-tools", "room", place(t, "room", &icons::BAG, "Make Room", 0, app.page == Page::Room && !trash)));
        if app.can_ask() || !app.uses.is_empty() {
            have.push(can_move("side-tools", "ai", place(t, "ai", &icons::ASK, "AI Activity", app.thinking.len(), app.page == Page::Ai)));
        }
        tools.extend(in_order("side-tools", have));
    }
    let mut all: Vec<El> = crate::profiles::switch(app, t).into_iter().collect();
    all.extend(in_order("parts", vec![("mail", in_order("side", mail)), ("folders", folders), ("searches", searches), ("people", people), ("lists", lists), ("tools", tools)]));
    col().w(crate::shape::side_w(app)).h_full().fill(t.side)
        .child(top)
        .child(col().key("side").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).scroll_edge_fade(26.0).child(col().role("navigation").label("Mailboxes").focus_group().focus_group_axis(rune::FocusGroupAxis::Vertical).focus_group_memory(true).w_full().pl(4.0).pr(10.0).pb(10.0).children(all)).scroll_bar(kit))
        .child(el().w_full().h(hair).fill(t.edge))
        .children(crate::practice::sign(app, t))
        .child(status(app, t))
}
