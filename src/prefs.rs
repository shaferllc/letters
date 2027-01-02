//! What someone has chosen in Settings.

use rune::Tx;
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::store::Store;

/// What a list is grouped by, what each group is grouped by, and the order of groups and of what's
/// in them. The words are in `groups.rs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub group: String,
    pub inner: String,
    pub groups: String,
    pub order: String,
}

impl Default for Layout {
    fn default() -> Self {
        Self { group: "none".into(), inner: "none".into(), groups: "newest".into(), order: "newest".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// system, light or dark.
    pub theme: String,
    /// Whether Letters opens on Today.
    pub home: bool,
    /// The tab to begin on.
    pub tab: String,
    /// Shorter rows, with no preview.
    pub compact: bool,
    /// Taller rows, with room around them.
    pub airy: bool,
    /// The typeface messages are read in. The words are in `theme.rs`.
    pub face: String,
    /// Whether sending, clearing the inbox and the like make a sound.
    pub sounds: bool,
    /// Whether keys act on the conversation being pointed at.
    pub points: bool,
    /// Whether rows show what a message is about, to press there.
    pub glance: bool,
    /// Whether a card about it is drawn over a message, which kinds have none, and whether a delivery's has a map.
    pub hats: bool,
    pub hats_off: Vec<String>,
    pub maps: bool,
    /// How the list is arranged, and how Everything Else is.
    pub layout: Layout,
    pub rest: Layout,
    /// Whether groups begin shut.
    pub folded: bool,
    /// Parts of the sidebar that are shut.
    pub shut: Vec<String>,
    /// The size of plain messages, in points.
    pub size: i64,
    /// What opens after archiving or deleting: next, or nothing.
    pub after: String,
    /// Whether opening a message marks it read.
    pub marks_read: bool,
    /// Whether people's mail is shown as designed too.
    pub designed: bool,
    /// Whether pictures load without asking.
    pub pictures: bool,
    /// Whether what's been read is put under a cover in the inbox.
    pub cover: bool,
    /// Whether a right-click opens the wheel instead of the menu.
    pub wheel: bool,
    /// Whether designed mail turns dark with the window.
    pub dark_mail: bool,
    /// Whether pictures in stories from feeds load by themselves.
    pub feed_pictures: bool,
    /// What a long swipe does each way: archive, delete, mark, snooze or nothing.
    pub right: String,
    pub left: String,
    /// How long a message can be called back, in seconds.
    pub wait: i64,
    /// The account new messages go from.
    pub from: String,
    /// Days to wait for an answer before saying there's been none.
    pub remind: i64,
    /// Whether a new sign-in code is copied by itself.
    pub copies_codes: bool,
    /// When messages with codes are archived: used, day or never.
    pub codes: String,
    pub invites: bool,
    /// Whether nothing but sign-in codes is told from 10 PM to 7 AM.
    pub quiet: bool,
    /// Whether alerts about what fixed itself are put away.
    pub closes: bool,
    /// Whether promises with a day in them are noticed.
    pub promises: bool,
    /// Whether receipts are saved, and where. Nowhere means a folder of their own at home.
    pub receipts: bool,
    pub receipts_dir: String,
    pub menu_bar: bool,
    /// Whether the icon there moves.
    pub rings: bool,
    /// What the number in the menu bar counts: people, all or none.
    pub counts: String,
    /// Whether the Dock shows that number too.
    pub badge: bool,
    /// How soon mail is suspected: low, normal or high.
    pub spam: String,
    /// What the filter moves to junk by itself: sure, all or never.
    pub junk: String,
    /// Days each category stays in the inbox, where someone has chosen.
    pub stays: std::collections::HashMap<String, i64>,
    /// The hour each category arrives at, for those that wait for one.
    pub arrives: std::collections::HashMap<String, i64>,
    /// The hour the daily brief is made.
    pub hour: i64,
    pub model: String,
    /// Whether first messages wait to be let in.
    pub door: bool,
    /// Whether only people on the allow list get in.
    pub strict: bool,
    /// Whether messages are looked over before they go.
    pub checks: bool,
    /// Whether the look over a message is about how it comes across too.
    pub tone: bool,
    /// The shortcut that opens a new message from any app.
    pub anywhere: String,
    /// Whether the words in attachments are read, for searching.
    pub inside: bool,
    /// Whether read messages in a long conversation start folded.
    pub folds: bool,
    /// The look and the accent colour. The words are in `theme.rs`.
    pub look: String,
    pub accent: String,
    /// How much moves: all, or none for only fades. Empty follows the Mac.
    pub motion: String,
    /// When the window locks. The words are in `lock.rs`.
    pub lock: String,
    /// Whether checklists are made when the mail shows there's one to keep.
    pub finds_lists: bool,
    /// Whether offers are put away once they've ended.
    pub expires: bool,
    /// Whether marks like **this** become formatting.
    pub rich: bool,
    /// The hour the day's digest is made up.
    pub digest_hour: i64,
    /// Whether to look for new versions.
    pub updates: bool,
    /// Whether each mailbox gets a morning brief of its own.
    pub each_brief: bool,
    /// Whether Claude drafts a follow-up by itself once an answer is late.
    pub follows: bool,
    /// Whether odd links are looked at before they open.
    pub wary: bool,
    /// Whether the week stands beside the mail.
    pub strip: bool,
    /// Whether the map of categories is over the list.
    pub map: bool,
    /// What's shown on a message that's pointed at: icons, words, or nothing when off.
    pub hover: String,
    /// How wide the list is: narrow, wide, or nothing for the usual.
    pub wide: String,
    /// Whether the sidebar says how much is in each place.
    pub side_counts: bool,
    /// Whether the clock runs to 24, and the week begins on Monday.
    pub day_long: bool,
    pub monday: bool,
    /// The sidebar: all of it, pictures only (icons) or none (hidden), and how wide it and the list were pulled. 0 is the usual.
    pub side_show: String,
    pub side_wide: i64,
    pub list_wide: i64,
    /// Whether the list goes away while a message is open.
    pub tucks: bool,
    /// Whether blocking someone asks their list to stop too, and whether a search finds what's blocked.
    pub block_leaves: bool,
    pub finds_blocked: bool,
    /// Words whose stories are skipped in Feeds, with commas between.
    pub feed_mutes: String,
    /// Tabs and buttons made from a search or some categories.
    pub made: Vec<crate::kinds::Made>,
    /// Whether each mailbox and tab keeps what was picked on its map.
    pub keeps_kinds: bool,
    /// The color and picture someone chose for a category, by its name.
    pub kind_looks: std::collections::BTreeMap<String, (String, String)>,
    /// What the number beside a place in the sidebar counts, where it isn't everything: unread or none.
    pub count_as: std::collections::BTreeMap<String, String>,
    /// Keys someone changed: the one Letters comes with, and the one that does it now.
    pub keys: std::collections::BTreeMap<String, String>,
    /// The same for the menus, by what the item does.
    pub menu_keys: std::collections::BTreeMap<String, String>,
    /// Whether each profile has an arrangement of its own.
    pub mine_each: bool,
    /// How each menu, bar and part of the sidebar has been arranged, by its name in `mine.rs`.
    pub mine: std::collections::BTreeMap<String, crate::mine::Way>,
    /// Whether conversations are summed up by this Mac's own model instead of Claude.
    pub gist_here: bool,
    /// Who answers what Letters asks: claude, mac for the model macOS has, or own for one at an address.
    pub thinker: String,
    pub own_at: String,
    pub own_model: String,
    /// Whether that one has a key, so the Keychain is only asked when it does.
    pub own_key: bool,
    /// Whether mail is found by Spotlight.
    pub spotlight: bool,
    /// How many years of mail are kept here, or 0 for only what comes through. And how much, in megabytes.
    pub offline: i64,
    pub offline_most: i64,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            home: true,
            tab: "tab-people".into(),
            compact: false,
            airy: false,
            face: String::new(),
            sounds: false,
            points: true,
            glance: true,
            hats: true,
            hats_off: Vec::new(),
            maps: true,
            layout: Layout::default(),
            rest: Layout { group: "category".into(), ..Layout::default() },
            folded: false,
            shut: Vec::new(),
            size: 14,
            after: "next".into(),
            marks_read: true,
            designed: false,
            pictures: false,
            cover: false,
            wheel: false,
            dark_mail: true,
            feed_pictures: true,
            right: "archive".into(),
            left: "delete".into(),
            wait: 10,
            from: String::new(),
            remind: 0,
            copies_codes: false,
            codes: "used".into(),
            invites: true,
            quiet: false,
            closes: true,
            promises: true,
            receipts: true,
            receipts_dir: String::new(),
            menu_bar: true,
            rings: true,
            counts: "people".into(),
            badge: true,
            spam: "normal".into(),
            junk: "sure".into(),
            stays: std::collections::HashMap::new(),
            arrives: std::collections::HashMap::new(),
            hour: 6,
            model: "sonnet".into(),
            door: true,
            strict: true,
            wary: true,
            checks: true,
            tone: true,
            anywhere: "ctrl+alt+m".into(),
            look: String::new(),
            accent: String::new(),
            motion: String::new(),
            lock: String::new(),
            finds_lists: true,
            expires: true,
            rich: true,
            inside: true,
            folds: true,
            digest_hour: 7,
            updates: true,
            each_brief: false,
            follows: false,
            strip: false,
            map: true,
            hover: "icons".into(),
            wide: String::new(),
            side_counts: true,
            day_long: false,
            monday: false,
            side_show: String::new(),
            side_wide: 0,
            list_wide: 0,
            tucks: false,
            block_leaves: true,
            finds_blocked: false,
            feed_mutes: String::new(),
            made: Vec::new(),
            keeps_kinds: true,
            kind_looks: std::collections::BTreeMap::new(),
            count_as: std::collections::BTreeMap::new(),
            keys: std::collections::BTreeMap::new(),
            menu_keys: std::collections::BTreeMap::new(),
            mine_each: false,
            mine: std::collections::BTreeMap::new(),
            gist_here: false,
            thinker: "claude".into(),
            own_at: String::new(),
            own_model: String::new(),
            own_key: false,
            spotlight: false,
            offline: 0,
            offline_most: 2000,
        }
    }
}

impl Prefs {
    pub fn read(store: &Store) -> Self {
        let Some(kept) = store.setting("prefs") else { return Self::default() };
        let mut p: Self = serde_json::from_str(&kept).unwrap_or_default();
        // 0.15 arranged every list alike.
        if !kept.contains("\"layout\"") {
            p.layout = serde_json::from_str(&kept).unwrap_or_default();
        }
        crate::ui::keep_time(&p);
        p
    }

    /// Whether it's a time to keep quiet, by the hour.
    pub fn hushed(&self, hour: u32) -> bool {
        self.quiet && !(7..22).contains(&hour)
    }

    /// How many points against a message make it suspect.
    pub fn enough(&self, normal: f64) -> f64 {
        match self.spam.as_str() {
            "low" => normal + 1.5,
            "high" => normal - 1.0,
            _ => normal,
        }
    }
}

impl App {
    /// Changes a setting, keeps it, and makes it so.
    pub fn prefer(&mut self, change: impl FnOnce(&mut Prefs), tx: &mut Tx) {
        let keys = self.prefs.anywhere.clone();
        change(&mut self.prefs);
        crate::ui::keep_time(&self.prefs);
        if keys != self.prefs.anywhere {
            self.set_shortcut();
        }
        self.store.set_setting("prefs", &serde_json::to_string(&self.prefs).unwrap_or_default()).ok();
        self.apply_look(tx);
        self.set_menu_bar();
        self.sweep_suspects();
        // Some of these decide what's in the inbox.
        self.refresh();
    }

    /// Matches the window frames to the colours inside them.
    pub fn apply_look(&self, tx: &mut Tx) {
        tx.set_color_scheme(match self.prefs.theme.as_str() {
            "light" => rune::ColorScheme::Light,
            "dark" => rune::ColorScheme::Dark,
            _ => rune::ColorScheme::System,
        });
    }

    pub fn open_settings_at(&mut self, pane: crate::settings::Pane, tx: &mut Tx) {
        self.pane = pane;
        if pane == crate::settings::Pane::Text {
            self.open_sheet();
        }
        self.activity = self.store.logged().unwrap_or_default();
        self.open_settings(tx);
    }

    pub fn open_settings(&mut self, tx: &mut Tx) {
        self.own_form();
        if cfg!(test) {
            self.peek = true;
        } else if self.settings_open {
            tx.focus_window("settings");
        } else {
            self.settings_open = true;
            tx.open_shared_window(
                rune::SharedWindowSpec::new("settings", "Letters Settings", (960.0, 700.0), crate::settings::view)
                    .min_size((820.0, 480.0))
                    .poll(crate::settings::poll)
                    .on_close(|s: &mut App, _| {
                        s.settings_open = false;
                        s.editing = None;
                    }),
            );
        }
    }
}
