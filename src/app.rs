//! What the window shows, and what a person does with it: read, archive, undo, search.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use rune::credentials::Credentials;
use rune::prefs::Prefs;
use rune::time::{SystemTime, UNIX_EPOCH};
use crate::tabs::Tab;
use rune::{AppHandle, Key, KeyEvent, PopupMenuRequest, TextEdit, Tx};

use crate::brief::Brief;
use crate::compose::{Draft, Writing};
use crate::lists::{List, ListForm, Task};
use crate::message::Extra;
use crate::provider::{Kind, domain};
use crate::rules::Rule;
use crate::setup::Setup;
use crate::sorts::Sort;
use crate::piles::Pile;
use crate::store::{Change, Edit, Logged, Mail, Store};
use crate::sync::{self, Arrived, Job, Login, News};
use crate::tidy::RuleForm;

pub const APP_ID: &str = "app.letters";
const UNDO_LIMIT: usize = 100;
/// How long a notice stays, in seconds.
const NOTICE: f64 = 6.0;
/// How recent mail must be to make a notification, in seconds.
const FRESH: i64 = 15 * 60;
pub const LIST: &str = "list";
pub const READER: &str = "reader";

/// Which conversations are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    Inbox,
    Snoozed,
    /// What looks like spam and hasn't been called either way.
    Suspects,
    /// The mail services' own junk folders.
    Junk,
    /// First messages from people, waiting to be let in.
    Door,
    /// Mail that comes once a day.
    Digest,
    /// What's waiting for the hour it arrives at.
    Coming,
    /// The two piles.
    Aside,
    Later,
    /// What's pinned, wherever it is now.
    Pins,
    /// What they sent, and the conversations it's in.
    Sent,
    /// What's kept and out of the inbox.
    Archive,
    /// A group of people's mail.
    Group,
}

impl Shelf {
    /// Whether it lists more than the inbox.
    pub fn is_wide(self) -> bool {
        matches!(self, Self::Pins | Self::Sent | Self::Archive | Self::Group)
    }
}

/// What the right side shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Read,
    Write,
    Drafts,
    Rule,
    Tasks,
    ListForm,
    Today,
    /// Clearing the inbox a sender at a time.
    Pass,
    /// Every file that came by mail.
    Files,
    /// What changed, and a newer version when there is one.
    News,
    /// Everything with one person.
    Person,
    /// What renews.
    Subs,
    /// What AI has done.
    Ai,
    /// Who's allowed and who isn't.
    Gate,
    /// The way to 1.0.
    Road,
    /// How everything works.
    Help,
    /// Words kept from messages.
    Clips,
    /// The week's newsletters, together.
    Issue,
    /// Several conversations on one page.
    Together,
    /// The week, looked back on.
    Week,
    /// Large mail, old mail and duplicates.
    Room,
    /// Groups, birthdays and who's been quiet.
    Folk,
    /// Projects, and how far along each conversation is.
    Plans,
    /// The calendar.
    Agenda,
    /// Flights, hotels and cars, in order.
    Trips,
    Feeds,
    /// Bills, refunds, trials and papers.
    Purse,
    Dev,
    /// Folders on the server.
    Places,
    Guard,
    /// One message at a time.
    Sweep,
    /// Everyone who sends lists, to stop them.
    Quit,
}

/// What a notice offers to take back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undo {
    Nothing,
    Archive,
    Send,
    /// Unblocks who was just blocked, and brings back what that moved.
    Block,
    /// Offers to bring up what was promised.
    Promise,
    /// Takes back a move to a folder.
    Folder,
    /// Takes back a change to the calendar.
    Event,
    /// Puts what was called not junk back in Junk.
    Freed,
}

/// A move that can be taken back, and its place in the log.
pub struct Step {
    ids: Vec<i64>,
    change: Change,
    pub logged: i64,
}

pub struct Notice {
    pub text: String,
    pub undo: Undo,
    /// When to stop showing it, once it has been shown.
    until: Option<f64>,
}

/// How many messages a search finds at each key. More are found once someone asks for them all.
const AS_TYPED: usize = 400;

/// A search the servers were asked to help with.
pub struct Everywhere {
    pub words: String,
    /// Accounts still looking.
    pub waiting: usize,
    /// Whether every account could look.
    pub whole: bool,
}

/// One conversation in the list, or several from one automatic sender.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub thread: i64,
    pub key: String,
    pub name: String,
    pub address: String,
    pub account: String,
    pub subject: String,
    pub snippet: String,
    pub received: i64,
    pub count: usize,
    pub unread: bool,
    pub tab: Tab,
    pub sort: Option<Sort>,
    /// Whether it was snoozed and has come back.
    pub back: bool,
    /// What the headings over it say already.
    pub under: crate::groups::Under,
    /// Which folder it's in, in Junk.
    pub mess: Option<crate::mess::Mess>,
    pub pinned: bool,
    /// What it's about, to show and press.
    pub bits: Vec<crate::glance::Bit>,
}

/// Someone with mail in the inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correspondent {
    pub address: String,
    pub name: String,
    pub count: usize,
}

/// A message on screen in full.
#[derive(Clone, Debug)]
pub struct Letter {
    pub mail: Mail,
    pub body: String,
    pub attachments: Vec<String>,
    pub extra: Extra,
    pub has_html: bool,
    /// The code it gives for signing in.
    pub code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Checking,
    /// When it last finished, in seconds since 1970.
    Checked(i64),
    Offline(String),
    /// Its password doesn't work, or isn't in the Keychain.
    Denied,
}

pub struct Account {
    pub email: String,
    pub kind: Kind,
    /// The address it signs in with.
    pub login: String,
    pub status: Status,
    jobs: Option<Sender<Job>>,
    /// Which thread's news to believe.
    pub run: u64,
}

pub struct App {
    pub store: Store,
    pub creds: Credentials,
    /// Passwords the Keychain has given since Letters opened, by account, so it's asked for each once.
    pub given: std::cell::RefCell<HashMap<String, String>>,
    pub handle: Option<AppHandle<Self>>,
    /// Whether the mail here is made up, to try things on.
    pub practice: bool,
    /// The real one, while it waits behind the practice inbox.
    pub real: Option<Box<Self>>,
    pub accounts: Vec<Account>,
    /// The account whose mail is listed, or every one's.
    pub only: Option<String>,
    runs: u64,

    pub setup: Setup,
    /// Whether setup is up to add another account.
    pub adding: bool,

    pub mail: Vec<Mail>,
    /// The conversations listed, newest first.
    pub rows: Vec<Row>,
    pub senders: Vec<Correspondent>,
    pub rules: Vec<Rule>,
    pub rule: RuleForm,
    pub lists: Vec<List>,
    /// The list on screen, what's on it, and which of those are unfolded.
    pub list_open: i64,
    pub tasks: Vec<Task>,
    pub unfolded: HashSet<i64>,
    /// How many are left on each list.
    pub left: Vec<(i64, usize)>,
    pub list_form: ListForm,
    /// Conversations put off, and until when.
    pub asleep: HashMap<i64, i64>,
    /// What's on a pile, when each conversation last had mail, and what's been brought up while answering them all.
    pub piles: HashMap<i64, (crate::piles::Pile, i64)>,
    pub newest: HashMap<i64, i64>,
    pub answering: Option<HashSet<i64>>,
    /// Senders whose mail makes a notification.
    pub watched: Vec<String>,
    /// Why each suspected message looks like spam.
    pub suspects: HashMap<i64, String>,
    pub shelf: Shelf,
    /// Pages drawn for the open conversation, whether each message is shown as one, and which
    /// have been allowed their pictures.
    pub webs: HashMap<i64, crate::web::Web>,
    /// The cards over messages, the maps they have by city, and the letters in the Postal Service's digests.
    pub hats: crate::hat::Hats,
    pub maps: HashMap<String, Option<rune::Pixels>>,
    pub pieces: HashMap<i64, Vec<(rune::Pixels, f32)>>,
    pub designed: HashMap<i64, bool>,
    pub with_pictures: HashSet<i64>,
    pub wheel: Option<crate::wheel::Wheel>,
    /// Where the pointer last was over the list, and how big the window is.
    pub pointer_at: (f32, f32),
    pub space: std::cell::Cell<(f32, f32)>,
    /// What's typed to find a setting.
    pub setting_find: TextEdit,
    pub week: crate::week::Week,
    pub room: crate::room::Room,
    pub sweep: crate::sweep::Sweep,
    /// How many conversations are under the cover.
    pub covered: usize,
    /// Messages shown in their own colours though the window is dark.
    pub own_colors: HashSet<i64>,
    /// The link under the pointer, and the message it's in.
    pub over: Option<(i64, String)>,
    /// Files asked for that haven't come yet.
    pub wanted: Vec<(i64, crate::files::Want)>,
    pub activity: Vec<Logged>,
    pub asking: crate::claude::Asking,
    /// Whether Claude is writing the draft on screen.
    pub ghost: bool,
    pub bills: Vec<crate::money::Bill>,
    /// What each message said about money, as it was read.
    pub tells: HashMap<i64, crate::money::Tells>,
    pub boxes: Vec<crate::money::Delivery>,
    /// Sent messages nobody answered in time, by Message-ID, and when the next one is due.
    pub unanswered: Vec<(String, Draft)>,
    pub with: crate::with::With,
    pub drops: crate::with::Drops,
    pub next_unanswered: Option<i64>,
    /// The bar that finds anything, and the line of it that's picked.
    pub bar: Option<TextEdit>,
    pub bar_at: usize,
    pub page: Page,
    pub tab: Tab,
    /// How many conversations each tab has, in the order they're shown.
    pub tab_counts: [usize; 4],
    /// Where senders were put by hand, by address.
    pub placed: HashMap<String, String>,
    /// The category each sender was put in.
    pub sorted: HashMap<String, String>,
    /// The category being looked at.
    pub sort: Option<Sort>,
    pub today: crate::today::Today,
    /// An answer being written on Today, and the message it's to.
    pub quick: Option<(i64, TextEdit)>,
    /// Where the slash menu is, and a slash it was closed for.
    pub slash_at: usize,
    pub slash_off: Option<usize>,
    pub promises: Vec<crate::promise::Promise>,
    /// One that has just been noticed.
    pub offered: Option<crate::promise::Promise>,
    pub filed: Vec<crate::shelf::Filed>,
    pub files_find: TextEdit,
    pub files_sort: crate::shelf::Sort,
    /// Accounts still looking for files.
    pub files_waiting: usize,
    pub pass: crate::pass::Pass,
    /// The headers on screen.
    pub heads: Option<crate::heads::Heads>,
    /// Senders whose mail is never tidied away by age.
    pub lasting: Vec<String>,
    /// Whether Activity shows what's said to the servers, and how much of it has been drawn.
    pub live: bool,
    pub wired: (u64, u64),
    pub junk: Vec<Mail>,
    /// How many conversations are in junk.
    pub junk_count: usize,
    /// How many are in each folder in Junk, which one is listed, and the senders someone has put in one.
    pub mess_counts: [usize; 8],
    pub mess: Option<crate::mess::Mess>,
    pub messes: HashMap<String, String>,
    /// What each message was taken to be about, and what that went by.
    pub guessed: std::cell::RefCell<HashMap<i64, ((bool, usize, usize), crate::sorts::Sort)>>,
    pub mess_known: std::cell::RefCell<HashMap<i64, Option<crate::mess::Mess>>>,
    /// How many messages each account's junk folder holds, when that's more than are listed.
    pub junk_all: HashMap<String, usize>,
    /// When each account's junk was last looked at.
    pub junk_at: HashMap<String, i64>,
    /// Senders whose mail goes straight to junk.
    pub blocked: HashSet<String>,
    /// Inbox messages that offer a way to unsubscribe.
    pub leavable: HashSet<i64>,
    /// The invitations in the inbox, by message.
    pub invites: HashMap<i64, crate::invites::Invite>,
    /// The files messages came with, and what each says at a glance, as they were found.
    pub attached: std::cell::RefCell<HashMap<i64, Vec<String>>>,
    pub glanced: std::cell::RefCell<HashMap<i64, ((Option<crate::sorts::Sort>, usize, usize), Option<crate::glance::Bit>)>>,
    /// When old invitations were last looked for.
    cleared: i64,
    /// Trouble that was told, and when.
    pub told: HashMap<String, i64>,
    /// The row two fingers moved aside, and where it is.
    pub slide: Option<crate::slide::Slide>,
    pub slid: rune::Live<[f32; 2]>,
    pub lively: crate::lively::Lively,
    /// How the mail looked at so far says to stop it.
    pub leaves: std::cell::RefCell<HashMap<i64, Option<crate::message::Leave>>>,
    pub quit: crate::quit::Quit,
    /// Settings being typed, and the style being tried with what was there before it.
    pub sheet: crate::sheet::Sheet,
    /// Cards someone wrote, by category, and the one being written.
    pub crafts: crate::craft::Crafts,
    pub bench: Option<crate::craft::Bench>,
    pub sort_name: TextEdit,
    pub worn: Option<(String, crate::prefs::Prefs)>,
    /// Conversations just called not junk, which Undo puts back.
    pub freed: Vec<i64>,
    /// Whether an unsubscribe is under way.
    pub leave: crate::leave::Queue,
    pub writing: Option<Writing>,
    pub jot: crate::jot::Jot,
    pub desks: crate::desk::Desks,
    pub people: crate::folk::People,
    pub plans: crate::plan::Plans,
    pub agenda: crate::agenda::Agenda,
    /// Times offered to people, until they pick.
    pub holds: Vec<crate::spare::Hold>,
    pub hours: crate::hours::Hours,
    pub purse: crate::purse::Purse,
    pub dev: crate::dev::Dev,
    pub places: crate::places::Places,
    pub profiles: crate::profiles::Profiles,
    pub offline: crate::offline::Offline,
    pub ear: Option<crate::ear::Ear>,
    pub spotlighting: bool,
    #[cfg(test)]
    pub test_scripts: Option<PathBuf>,
    pub mind: crate::mind::Mind,
    pub trips: Vec<Vec<crate::trip::Part>>,
    /// Travel mail that no trip could be read from.
    pub travel: Vec<Mail>,
    pub lock: crate::lock::Lock,
    pub road: crate::road::Road,
    /// How far down the list has been pulled past its top, and how far it's scrolled.
    pub pull: f32,
    pub scrolled: std::rc::Rc<std::cell::Cell<f32>>,
    /// Which of the menu items that come and go are there.
    pub menus: u64,
    /// When checklists were last looked for.
    pub lists_looked: i64,
    /// Who was just blocked, for Undo.
    pub help: crate::help::Help,
    pub reading_in: crate::reading::Reading,
    /// What someone calls conversations, by conversation.
    pub called: HashMap<i64, String>,
    /// Whether what's open has a table worth copying.
    pub has_table: bool,
    pub tour: crate::tour::Tours,
    /// How many times another list has been shown. That one is just there, with nothing moving.
    pub lists_shown: usize,
    /// Only the message shows, without the sidebar and the list.
    pub alone: bool,
    /// The envelope leaving, until when, and how many have.
    pub flying: Option<Option<f64>>,
    pub flights: usize,
    /// What was just snoozed, and how far down the window it was. None while it's a message that's leaving.
    pub slept: Option<(String, String, f32)>,
    /// Whether a message's files are being read now. One at a time.
    pub reading_inside: bool,
    /// What the allow and block lists say, and the page of them.
    pub lists_say: HashMap<String, bool>,
    pub deck: crate::gate::Deck,
    /// What people are called, by address, for the lists.
    pub names: HashMap<String, String>,
    /// What's on the calendar around open invitations, by the midnight they start from.
    pub days: HashMap<i64, crate::cal::Day>,
    /// Where the search was found inside the files of the open messages.
    pub within: HashMap<i64, crate::inside::Spot>,
    /// A search by meaning.
    pub kin: Option<crate::kin::Kin>,
    pub trove: crate::trove::Trove,
    pub shut: crate::shut::Shut,
    pub guard: crate::guard::Guard,
    pub kept: crate::seal::Kept,
    pub feeds: crate::feeds::Feeds,
    pub share: crate::share::Share,
    pub breaches: crate::breach::Breaches,
    pub bulky: crate::bulky::Bulky,
    /// An odd link that was pressed, and mail that asks for money somewhere new.
    pub wary: Option<crate::wary::Wary>,
    pub wish: Option<crate::wish::Wish>,
    pub api: crate::api::Api,
    /// The appointment the open message confirms.
    pub visit: Option<crate::visit::Visit>,
    /// Which other apps are on this Mac.
    pub here: crate::here::Here,
    /// Setting up a phone, and how many times that's begun.
    pub phone: Option<crate::phone::Setup>,
    pub phones: u64,
    /// Everything about one message, while someone's looking at it.
    pub facts: Option<crate::facts::Facts>,
    /// What the map over the list shows.
    pub kinds: crate::kinds::Kinds,
    /// What's being arranged in Settings, and what's being dragged there.
    pub mine_at: &'static str,
    /// Whether that page shows the places to arrange, rather than the layouts to pick from.
    pub arranging: bool,
    pub mine_held: Option<crate::mine::Held>,
    /// A column being pulled wider, and the sidebar while it's arranged where it is.
    pub pull_wide: Option<crate::shape::Pull>,
    pub wiggle: Option<crate::shape::Wiggle>,
    /// What a heading in the sidebar is to say, while it's typed.
    pub mine_name: Option<rune::TextEdit>,
    /// Looking for sites to follow.
    pub scout: crate::scout::Scout,
    /// The form for an AI of one's own: what was found, the address and a new key.
    pub own: (crate::own::Found, TextEdit, TextEdit),
    /// That AI's key, once the Keychain has given it.
    pub ai_key: Option<String>,
    /// When it last looked. Nothing here is looked for in tests and the demo.
    here_at: Option<i64>,
    pub pay_care: HashMap<i64, String>,
    /// The open messages that were unread when it was opened, and the read ones someone unfolded.
    pub fresh: HashSet<i64>,
    pub unrolled: HashSet<i64>,
    /// Messages shown with what they answer.
    pub unquoted: HashSet<i64>,
    pub drafts: Vec<Draft>,
    pub scheduled: Vec<(Draft, i64)>,
    /// Pictures of senders, by address or by a company's site, and what was looked for when.
    pub faces: HashMap<String, rune::Pixels>,
    pub looked_for: HashMap<String, i64>,
    pub looking: bool,
    /// A sign-in code that just came, and the messages whose codes were copied.
    pub code: Option<crate::codes::Fresh>,
    pub used_codes: HashSet<i64>,
    /// What's selected on a drawn page.
    pub mark: Option<crate::web::Mark>,
    /// How wide drawn pages are on screen, for placing what's selected.
    pub page_shown: f32,
    /// The setting being typed, by the name it's kept under.
    pub editing: Option<(String, TextEdit)>,
    pub prefs: crate::prefs::Prefs,
    pub pane: crate::settings::Pane,
    pub settings_open: bool,
    /// Shows Settings in the main window, for tests and pictures of it.
    pub peek: bool,
    pub tray: Option<std::sync::Arc<std::sync::Mutex<rune::Tray>>>,
    /// Whether the icon there is the solid one, and whether it's moving.
    pub solid: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub ringing: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub perch: crate::perch::Perch,
    /// Whether macOS has been asked for less motion.
    pub calm: std::cell::Cell<bool>,
    pub shown: crate::menubar::Shown,
    /// A code to copy by itself.
    pub to_copy: Option<String>,
    pub contacts: Vec<(String, String)>,
    /// Apple Contacts, and the list of everyone.
    pub book: crate::book::Book,
    /// Drafts on their way out, and when each goes.
    pub outbox: Vec<(i64, i64)>,
    /// The picture being marked up, and the pictures that go with what's being written.
    pub ink: Option<crate::ink::Ink>,
    pub shots: HashMap<std::path::PathBuf, (rune::Pixels, f32, f32)>,
    /// Copies of one message to several people, for calling them all back.
    pub batch: Option<crate::pen::Batch>,
    pub everywhere: Option<Everywhere>,
    /// Searches worth keeping, by what was typed.
    pub searches: Vec<String>,
    /// Claude's briefs, by mailbox. The one with no name is of them all.
    pub briefs: HashMap<String, Brief>,
    pub briefing: Vec<String>,
    /// The mailbox Today is about, or all of them.
    pub today_of: Option<String>,
    /// What Claude made of a long conversation, and which one it's reading.
    pub gists: HashMap<i64, crate::gist::Gist>,
    pub reading: Option<i64>,
    /// Conversations kept at the top.
    pub pins: Vec<i64>,
    /// Messages at the door that were looked through for a sign-in code and have none.
    pub no_code: HashSet<i64>,
    /// First messages that answer nothing.
    pub alone_mail: HashSet<i64>,
    /// The pass phrase they were looked through for.
    pub phrase_was: String,
    /// Colors picked for accounts, by their place among the ones there are.
    pub colors: HashMap<String, usize>,
    pub updates: crate::updates::Updates,
    /// Messages from people who haven't been let in.
    pub held: HashSet<i64>,
    pub person: crate::person::Person,
    pub subs: Vec<crate::subs::Sub>,
    /// What AI has done, the ones still going, whose are shown, and the one that's unfolded.
    pub uses: Vec<crate::ai::Use>,
    pub thinking: Vec<i64>,
    pub uses_of: Option<bool>,
    pub use_open: Option<crate::ai::Use>,
    /// Searches of the servers that a page is waiting on.
    pub gathering: Vec<String>,
    /// The boards in Manifest, as last heard.
    pub boards: Vec<String>,
    /// Categories someone made, messages sorted by themselves, and a category being named.
    pub own_sorts: Vec<String>,
    pub sorted_one: HashMap<i64, String>,
    pub naming: Option<crate::sorts::Naming>,
    /// Messages on screen that were laid out as a page.
    pub made: HashSet<i64>,
    /// Messages fetched again because an early version kept only part of them.
    pub again: HashSet<i64>,
    /// Conversations that stay quiet, and senders whose mail comes once a day.
    pub mutes: HashSet<i64>,
    pub digest: Vec<String>,
    /// What's odd about who sent the messages on screen.
    pub strange: HashMap<i64, String>,
    /// The preview that's up, if one is.
    pub preview: Option<std::process::Child>,
    /// What to look at before the answer on Today goes.
    pub quick_notes: Vec<crate::check::Note>,
    pub brief_trouble: Option<String>,
    pub background: bool,
    /// The address whose mail is listed, or everyone's.
    pub sender: Option<String>,
    pub search: TextEdit,
    /// The search the list was last worked out for.
    pub listed: String,
    /// How long the last search took, in seconds, and what was typed since, and when.
    search_took: f64,
    /// Whether there's so much mail that searching waits for a pause.
    much: bool,
    typing: (String, f64),
    /// The rows picked, by key, and the one picking began at.
    pub aim: crate::aim::Aim,
    /// The rows under their headings, as listed.
    pub lines: Vec<crate::groups::Line>,
    /// Conversations in groups that are shut.
    pub hidden: HashSet<i64>,
    /// Groups that aren't as the rest are, open or shut.
    pub folds: HashSet<String>,
    /// Sections that show all they have.
    pub opened: HashSet<String>,
    pub picked: HashSet<String>,
    pub anchor: Option<String>,
    /// Shift or Command is down, so a press anywhere on a row picks it.
    pub picks_more: bool,
    pub open: Option<i64>,
    pub letters: Vec<Letter>,
    /// What a wider search found.
    pub results: Vec<Mail>,
    /// What just happened, and when to stop saying so.
    pub notice: Option<Notice>,
    /// The messages each archive took, last one last.
    pub undo: Vec<Step>,
    /// What was done, last one last, and how to take each back.
    pub deeds: Vec<crate::back::Deed>,
    /// When the snoozed and the waiting were last looked at.
    pub looked: i64,
    pub menu: Option<PopupMenuRequest>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The folder mail is kept in, made if need be and closed to other people on this Mac.
pub fn folder() -> Option<PathBuf> {
    let dir = Prefs::open(APP_ID).path()?.parent()?.join("Letters");
    std::fs::create_dir_all(&dir).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    Some(dir)
}

pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl App {
    pub fn launch() -> Self {
        let mut app = Self::over_mail(Credentials::system());
        app.look_for_crash();
        app.read_feeds();
        app.read_share();
        // With this much mail, a search is known to take long enough to wait for a pause.
        app.much = app.store.how_many().unwrap_or(0) > 50_000;
        app.search_took = if app.much { 1.0 } else { 0.0 };
        app.here = crate::here::Here::look();
        app.here_at = Some(now());
        app.lock_at_start();
        app.read_blanks_again();
        app.called = app.store.all_called().unwrap_or_default();
        if !app.creds.is_persistent() {
            app.setup.trouble = Some("Letters can’t reach the Keychain, so it will ask again next time.".into());
        }
        app
    }

    pub fn with(store: Store, creds: Credentials) -> Self {
        if !cfg!(test) {
            crate::mess::begin(&store);
        }
        let folds = Self::kept_folds(&store);
        let accounts = (store.accounts().unwrap_or_default().into_iter())
            .inspect(|(email, kind, _)| if *kind == Kind::Other { crate::servers::recall(&store, email) })
            .map(|(email, kind, login)| Account { email, kind, login, status: Status::Checking, jobs: None, run: 0 })
            .collect();
        let mut app = Self {
            rules: store.rules().unwrap_or_default(),
            rule: RuleForm::default(),
            lists: store.lists().unwrap_or_default(),
            list_open: 0,
            tasks: Vec::new(),
            unfolded: HashSet::new(),
            left: Vec::new(),
            list_form: ListForm::default(),
            asleep: store.asleep().unwrap_or_default(),
            piles: store.piles().unwrap_or_default(),
            newest: HashMap::new(),
            answering: None,
            watched: store.watched().unwrap_or_default(),
            suspects: store.verdicts().unwrap_or_default(),
            shelf: Shelf::Inbox,
            webs: HashMap::new(),
            hats: HashMap::new(),
            maps: HashMap::new(),
            pieces: HashMap::new(),
            designed: HashMap::new(),
            with_pictures: HashSet::new(),
            wheel: None,
            pointer_at: (0.0, 0.0),
            space: std::cell::Cell::new((1200.0, 780.0)),
            setting_find: TextEdit::default(),
            week: crate::week::Week::default(),
            room: Default::default(),
            sweep: crate::sweep::Sweep::default(),
            covered: 0,
            own_colors: HashSet::new(),
            over: None,
            wanted: Vec::new(),
            activity: Vec::new(),
            asking: crate::claude::Asking::default(),
            ghost: false,
            bills: Vec::new(),
            tells: HashMap::new(),
            boxes: Vec::new(),
            unanswered: Vec::new(),
            with: crate::with::With::default(),
            drops: crate::with::Drops::default(),
            next_unanswered: None,
            bar: None,
            bar_at: 0,
            page: Page::Read,
            tab: Tab::of(&crate::prefs::Prefs::read(&store).tab).unwrap_or_default(),
            tab_counts: [0; 4],
            placed: Self::kept_tabs(&store),
            sorted: Self::kept_sorts(&store),
            sort: None,
            today: crate::today::Today::default(),
            quick: None,
            slash_at: 0,
            slash_off: None,
            promises: Vec::new(),
            offered: None,
            filed: Vec::new(),
            files_find: TextEdit::new(""),
            files_sort: crate::shelf::Sort::default(),
            files_waiting: 0,
            pass: crate::pass::Pass::default(),
            heads: None,
            lasting: Vec::new(),
            live: false,
            wired: (0, 0),
            junk: Vec::new(),
            junk_count: 0,
            mess_counts: [0; 8],
            mess: None,
            messes: Self::kept_messes(&store),
            mess_known: Default::default(),
            guessed: Default::default(),
            attached: Default::default(),
            glanced: Default::default(),
            junk_all: HashMap::new(),
            junk_at: HashMap::new(),
            blocked: crate::junk::blocked(&store),
            leavable: HashSet::new(),
            leaves: Default::default(),
            quit: Default::default(),
            sheet: Default::default(),
            crafts: Default::default(),
            bench: None,
            sort_name: TextEdit::new(""),
            worn: None,
            freed: Vec::new(),
            invites: HashMap::new(),
            cleared: 0,
            told: HashMap::new(),
            slide: None,
            slid: rune::Live::new([0.0, 0.0]),
            lively: Default::default(),
            leave: crate::leave::Queue::default(),
            jot: crate::jot::Jot::default(),
            desks: crate::desk::Desks::default(),
            people: crate::folk::People::default(),
            plans: crate::plan::Plans::default(),
            agenda: crate::agenda::Agenda::default(),
            holds: Vec::new(),
            hours: crate::hours::Hours::default(),
            purse: crate::purse::Purse::default(),
            dev: crate::dev::Dev::default(),
            places: crate::places::Places::default(),
            profiles: crate::profiles::Profiles::default(),
            offline: crate::offline::Offline::default(),
            ear: None,
            spotlighting: false,
            #[cfg(test)]
            test_scripts: None,
            mind: crate::mind::Mind::default(),
            trips: Vec::new(),
            travel: Vec::new(),
            lock: crate::lock::Lock::default(),
            road: crate::road::Road::default(),
            pull: 0.0,
            scrolled: std::rc::Rc::default(),
            menus: 0,
            lists_looked: 0,
            help: crate::help::Help::default(),
            reading_in: crate::reading::Reading::default(),
            called: HashMap::new(),
            has_table: false,
            tour: crate::tour::Tours::default(),
            lists_shown: 0,
            alone: false,
            flying: None,
            flights: 0,
            slept: None,
            reading_inside: false,
            lists_say: HashMap::new(),
            deck: crate::gate::Deck::default(),
            names: HashMap::new(),
            days: HashMap::new(),
            within: HashMap::new(),
            kin: None,
            trove: crate::trove::Trove::default(),
            shut: crate::shut::Shut::default(),
            guard: crate::guard::Guard::default(),
            kept: crate::seal::Kept::default(),
            feeds: crate::feeds::Feeds::default(),
            share: crate::share::Share::default(),
            breaches: crate::breach::Breaches::default(),
            bulky: crate::bulky::Bulky::default(),
            wary: None,
            wish: None,
            api: crate::api::Api::default(),
            visit: None,
            scout: Default::default(),
            phone: None,
            phones: 0,
            facts: None,
            kinds: Default::default(),
            mine_at: "side",
            arranging: false,
            mine_held: None,
            pull_wide: None,
            wiggle: None,
            mine_name: None,
            here: crate::here::Here::ALL,
            own: (Default::default(), TextEdit::default(), TextEdit::new("").secure()),
            ai_key: None,
            here_at: None,
            pay_care: HashMap::new(),
            fresh: HashSet::new(),
            unrolled: HashSet::new(),
            unquoted: HashSet::new(),
            writing: None,
            drafts: Vec::new(),
            scheduled: Vec::new(),
            faces: HashMap::new(),
            looked_for: HashMap::new(),
            looking: false,
            code: None,
            used_codes: HashSet::new(),
            mark: None,
            page_shown: crate::web::WIDE,
            editing: None,
            prefs: crate::prefs::Prefs::read(&store),
            pane: crate::settings::Pane::default(),
            settings_open: false,
            peek: false,
            tray: None,
            solid: Default::default(),
            ringing: Default::default(),
            perch: Default::default(),
            calm: Default::default(),
            shown: crate::menubar::Shown::default(),
            to_copy: None,
            contacts: Vec::new(),
            book: crate::book::Book::default(),
            outbox: Vec::new(),
            batch: None,
            ink: None,
            shots: HashMap::new(),
            everywhere: None,
            searches: Vec::new(),
            briefs: Self::kept_briefs(&store),
            briefing: Vec::new(),
            today_of: None,
            gists: HashMap::new(),
            reading: None,
            pins: Vec::new(),
            colors: HashMap::new(),
            no_code: HashSet::new(),
            alone_mail: HashSet::new(),
            phrase_was: String::new(),
            updates: Default::default(),
            held: HashSet::new(),
            person: Default::default(),
            subs: Vec::new(),
            uses: Vec::new(),
            thinking: Vec::new(),
            uses_of: None,
            use_open: None,
            gathering: Vec::new(),
            boards: store.setting("boards").and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default(),
            quick_notes: Vec::new(),
            own_sorts: Vec::new(),
            sorted_one: HashMap::new(),
            naming: None,
            made: HashSet::new(),
            again: HashSet::new(),
            mutes: HashSet::new(),
            digest: Vec::new(),
            strange: HashMap::new(),
            preview: None,
            brief_trouble: None,
            background: crate::background::is_on(),
            store,
            creds,
            given: std::cell::RefCell::default(),
            handle: None,
            practice: false,
            real: None,
            accounts,
            only: None,
            runs: 0,
            setup: Setup::default(),
            adding: false,
            mail: Vec::new(),
            rows: Vec::new(),
            senders: Vec::new(),
            sender: None,
            search: TextEdit::new(""),
            listed: String::new(),
            search_took: 0.0,
            much: false,
            typing: Default::default(),
            aim: crate::aim::Aim::default(),
            lines: Vec::new(),
            hidden: HashSet::new(),
            folds,
            opened: HashSet::new(),
            picked: HashSet::new(),
            anchor: None,
            picks_more: false,
            open: None,
            letters: Vec::new(),
            results: Vec::new(),
            notice: None,
            deeds: Vec::new(),
            undo: Vec::new(),
            looked: 0,
            menu: None,
        };
        app.read_choices();
        app.read_faces();
        app.refresh();
        app.feed_lists();
        app.look_for_unanswered();
        app.read_holds();
        app
    }

    /// Reads everything someone has chosen, at the start and after going back to a backup.
    pub fn read_choices(&mut self) {
        let s = &self.store;
        self.lasting = s.setting("lasting").and_then(|l| serde_json::from_str(&l).ok()).unwrap_or_default();
        self.prefs = crate::prefs::Prefs::read(s);
        self.rules = s.rules().unwrap_or_default();
        self.lists = s.lists().unwrap_or_default();
        self.watched = s.watched().unwrap_or_default();
        self.placed = Self::kept_tabs(s);
        self.messes = Self::kept_messes(s);
        self.sorted = Self::kept_sorts(s);
        self.blocked = crate::junk::blocked(s);
        self.start_gate();
        self.colors = self.store.setting("colors").and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default();
        self.pins = self.store.setting("pins").and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default();
        self.read_quiet();
        self.read_people();
        self.read_projects();
        self.read_shut();
        self.read_made();
        self.read_hours();
        self.read_searches();
        self.read_profiles();
        self.read_sorts();
        self.read_crafts();
        self.read_promises();
    }

    /// Called once the window is up.
    pub fn ready(&mut self, handle: AppHandle<Self>) {
        let ticks = handle.clone();
        // The window's own clock may rest while it's closed, and what's snoozed or set for later can't.
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(30));
            ticks.update(|app, tx| {
                app.poll_time(tx);
            });
        });
        handle.update(|app, tx| {
            app.apply_look(tx);
            app.set_menu_bar();
            app.back_up_if_due();
            app.learn_boards();
            app.set_shortcut();
            app.unlock();
            let new = app.is_new_version() && !app.setting_up();
            if new {
                app.open_news(tx);
            }
            if app.prefs.home && app.page == Page::Read && app.open.is_none() && !app.setting_up() {
                app.open_today(tx);
            }
        });
        self.handle = Some(handle);
        self.read_leaving();
        self.read_breaches();
        self.wake_api();
        if self.tells() {
            // macOS asks once, the first time.
            rune_notify::request_permission(|_| {});
        }
        self.recover_outbox();
        for i in 0..self.accounts.len() {
            let a = &self.accounts[i];
            match self.login_of(a) {
                Some(who) => {
                    let (run, jobs) = self.connect(&who);
                    (self.accounts[i].run, self.accounts[i].jobs) = (run, jobs);
                }
                None => self.accounts[i].status = Status::Denied,
            }
        }
    }

    pub fn password_of(&self, a: &Account) -> Option<String> {
        if let Some(p) = self.given.borrow().get(&a.email) {
            return Some(p.clone());
        }
        let kept = self.creds.read_account(a.kind.service(), &a.email).ok()??;
        let p = String::from_utf8_lossy(kept.secret()).into_owned();
        self.given.borrow_mut().insert(a.email.clone(), p.clone());
        Some(p)
    }

    pub fn login_of(&self, a: &Account) -> Option<Login> {
        let password = self.password_of(a)?;
        Some(Login { email: a.email.clone(), kind: a.kind, login: a.login.clone(), password })
    }

    /// Whether an address is this account's.
    pub fn is_mine(&self, account: &str, address: &str) -> bool {
        ((self.accounts.iter())
            .filter(|a| a.email == account)
            .any(|a| a.email.eq_ignore_ascii_case(address) || a.login.eq_ignore_ascii_case(address)))
            || self.aliases(account).iter().any(|a| a.eq_ignore_ascii_case(address))
    }

    /// Starts a thread for an account.
    pub fn connect(&mut self, who: &Login) -> (u64, Option<Sender<Job>>) {
        self.runs += 1;
        let Some(handle) = self.handle.clone() else { return (self.runs, None) };
        let known = self.store.whole(&who.email).unwrap_or_default();
        let jobs = sync::start(handle, who.clone(), self.runs, known);
        let waiting = self.store.waiting(&who.email).unwrap_or_default();
        if !waiting.is_empty() {
            jobs.send(Job::Send(waiting)).ok();
        }
        (self.runs, Some(jobs))
    }

    /// Forgets an account's password and every message kept from it. The server is left alone.
    pub fn remove_account(&mut self, email: &str, tx: &mut Tx) {
        let Some(i) = self.accounts.iter().position(|a| a.email == email) else { return };
        let gone = self.accounts.remove(i);
        if let Some(kept) = self.password_of(&gone) {
            crate::google::hand_back(&kept);
        }
        self.creds.delete_account(gone.kind.service(), email).ok();
        self.given.borrow_mut().remove(email);
        if let Err(e) = self.store.forget(email) {
            self.say(&format!("Letters couldn’t remove all of its mail: {e}"));
        }
        self.rules = self.store.rules().unwrap_or_default();
        // A step back may hold messages that are gone now.
        self.undo.clear();
        self.deeds.clear();
        self.setup.found = None;
        if self.accounts.is_empty() {
            self.search.clear();
            self.setup_back(tx);
        }
        self.filter(None, tx);
        self.refresh();
    }

    /// Changes made here that an account's server doesn't have yet.
    pub fn unsent(&self, email: &str) -> usize {
        self.store.waiting(email).map_or(0, |w| w.len())
    }

    pub fn check(&mut self) {
        for a in &mut self.accounts {
            if let Some(jobs) = &a.jobs {
                jobs.send(Job::Check).ok();
                a.status = Status::Checking;
            }
        }
    }

    /// How all the accounts are doing, as one line. The worst news comes first.
    pub fn status(&self) -> Status {
        let several = self.accounts.len() > 1;
        let mut out = Status::Checked(now());
        for a in &self.accounts {
            match (&a.status, &out) {
                (Status::Denied, _) => return Status::Denied,
                (Status::Offline(why), Status::Checked(_) | Status::Checking) => {
                    out = Status::Offline(if several { format!("{}: {why}", a.email) } else { why.clone() });
                }
                (Status::Checking, Status::Checked(_)) => out = Status::Checking,
                (Status::Checked(at), Status::Checked(oldest)) if at < oldest => out = Status::Checked(*at),
                _ => {}
            }
        }
        out
    }

    /// A short name for an account, for the list.
    pub fn short(&self, email: &str) -> String {
        let name = |email: &str| match domain(email) {
            "gmail.com" => "Gmail".to_string(),
            "icloud.com" => "iCloud".into(),
            d => d.into(),
        };
        let mine = name(email);
        if self.accounts.iter().any(|a| a.email != email && name(&a.email) == mine) { email.into() } else { mine }
    }

    /// Takes in what the sync thread has to say.
    pub fn hear(&mut self, run: u64, news: News, tx: &mut Tx) {
        if self.setup.trying.as_ref().is_some_and(|t| t.run == run) {
            match news {
                News::Connected => self.signed_in(tx),
                News::Denied => self.setup_denied(tx),
                News::Offline(why) => self.setup_failed(why),
                _ => {}
            }
            return;
        }
        // Left over from an account since removed or signed in to again.
        if let Some(i) = self.accounts.iter().position(|a| a.run == run) {
            if let News::Brought(a) = &news {
                let email = self.accounts[i].email.clone();
                return self.brought(&email, a, tx);
            }
            self.take(i, news);
        }
    }

    /// Takes in what an account's thread has to say, by the account's place in the list.
    pub fn take(&mut self, i: usize, news: News) {
        let email = self.accounts[i].email.clone();
        match news {
            News::Connected => {
                self.accounts[i].status = Status::Checking;
                if !self.knows_sent_lately(&email) {
                    self.accounts[i].tell(Job::Wrote);
                }
                if !self.places.folders.contains_key(&email) {
                    self.accounts[i].tell(Job::Folders);
                }
            }
            News::Wrote(to, answers) => {
                self.store.together(|s| answers.iter().try_for_each(|a| s.set_answered(a))).ok();
                self.store.set_setting(&format!("answers {email}"), "1").ok();
                self.learned_sent(&email, &to);
                self.look_at_today();
            }
            News::Inbox(entries) => {
                let held = self.held(&email);
                let known = self.store.known(&email).unwrap_or_default();
                let there: HashMap<i64, bool> = entries.iter().map(|e| (e.id, e.seen)).collect();
                self.store
                    .together(|s| {
                        for (id, (inbox, seen)) in &known {
                            let now = there.get(id);
                            if now.is_some() != *inbox && !held.0.contains(id) {
                                s.set_inbox(*id, now.is_some())?;
                                if now.is_some() {
                                    s.set_junk(*id, false)?;
                                }
                            }
                            if let Some(now) = now.filter(|n| *n != seen && !held.1.contains(id)) {
                                s.set_seen(*id, *now)?;
                            }
                        }
                        Ok(())
                    })
                    .ok();
                self.refresh();
            }
            News::Arrived(arrived) => self.arrived(&email, &arrived),
            News::Found(words, found, last) => {
                let kept = self.store.known(&email).unwrap_or_default();
                self.store
                    .together(|s| {
                        // What's here already may have changes still waiting, so it stays as it is.
                        for a in found.iter().filter(|a| !kept.contains_key(&a.entry.id)) {
                            s.add(&email, &a.entry, a.received, &a.parsed, false)?;
                        }
                        Ok(())
                    })
                    .ok();
                if last {
                    self.files_waiting = self.files_waiting.saturating_sub(1);
                }
                if self.gathered(&words, last) {
                    return;
                }
                if self.page == Page::Files {
                    self.read_shelf();
                }
                if self.shelf.is_wide() {
                    self.list();
                }
                if let Some(e) = self.everywhere.as_mut().filter(|e| e.words == words) {
                    if last {
                        e.waiting = e.waiting.saturating_sub(1);
                    }
                    self.list();
                }
            }
            News::Sent(changes) => {
                self.store
                    .together(|s| changes.iter().try_for_each(|e| s.sent(e.id, e.change)))
                    .ok();
            }
            News::Surveyed(want, some, last) => self.surveyed(&email, &want, some, last),
            News::Binned(ids, last) => self.binned(&email, &ids, last),
            News::Refiled(ids, last) => self.refiled(&email, &ids, last),
            News::Unbinned(ids) => self.unbinned(&email, &ids),
            // The window has to turn to it, so `hear` does this one.
            News::Brought(_) => {}
            News::Folders(all) => self.got_folders(&email, all),
            News::Folder(name, some, last) => self.got_folder(&email, &name, some, last),
            News::Wouldnt(why) => self.say(&format!("{email} wouldn’t do that: {why}")),
            News::Whole(id, raw) => self.got_files(id, raw),
            News::Head(id, raw) => self.got_heads(id, raw),
            News::Samples(sent) => {
                let bodies: Vec<String> = sent.into_iter().map(|p| p.body).collect();
                self.got_samples(&email, &bodies);
            }
            News::Junked(arrived) => {
                let kept = self.store.known(&email).unwrap_or_default();
                self.store
                    .together(|s| {
                        arrived.iter().filter(|a| !kept.contains_key(&a.entry.id)).try_for_each(|a| s.add(&email, &a.entry, a.received, &a.parsed, false))
                    })
                    .ok();
            }
            News::Emptied(n) => self.say(&format!("Moved {} from Junk to the trash", plural(n, "message"))),
            News::Junk(entries, all) => {
                self.junk_all.insert(email.clone(), all);
                let (held, read) = self.held(&email);
                let there: HashSet<i64> = entries.iter().map(|e| e.id).collect();
                self.store
                    .together(|s| {
                        for id in s.junk_of(&email)?.into_iter().filter(|id| !there.contains(id) && !held.contains(id)) {
                            s.set_junk(id, false)?;
                        }
                        for id in there.iter().filter(|id| !held.contains(id)) {
                            s.set_junk(*id, true)?;
                            s.set_gone(*id, true)?;
                        }
                        // Read somewhere else is read here.
                        for e in entries.iter().filter(|e| !read.contains(&e.id)) {
                            s.set_seen(e.id, e.seen)?;
                        }
                        Ok(())
                    })
                    .ok();
                self.refresh();
            }
            News::Done => {
                self.accounts[i].status = Status::Checked(now());
                if self.apply_rules(&email, &[], now()) > 0 {
                    self.refresh();
                }
                self.clear_invites(now());
                self.clear_codes(now());
                self.tidy(now());
                self.close_fixed(now());
                self.look_for_receipts();
                self.sweep_suspects();
                self.junk_if_due(&email, now());
                self.next_inside();
                self.find_lists_if_due();
                self.look_for_logos();
            }
            News::Offline(why) => self.accounts[i].status = Status::Offline(why),
            News::Denied => {
                self.accounts[i].jobs = None;
                self.accounts[i].status = Status::Denied;
            }
        }
    }

    fn arrived(&mut self, email: &str, arrived: &[Arrived]) {
        let before = self.store.known(email).unwrap_or_default();
        // Something done here since the server was asked counts for more than its answer.
        let held = self.held(email);
        let mut sure: Vec<i64> = Vec::new();
        self.store
            .together(|s| {
                for a in arrived {
                    let id = a.entry.id;
                    let was = before.get(&id);
                    s.add(email, &a.entry, a.received, &a.parsed, true)?;
                    if let Some((inbox, _)) = was.filter(|_| held.0.contains(&id)) {
                        s.set_inbox(id, *inbox)?;
                    }
                    if let Some((_, seen)) = was.filter(|_| held.1.contains(&id)) {
                        s.set_seen(id, *seen)?;
                    }
                    // An answer to something snoozed wakes it.
                    if was.is_none() {
                        s.set_asleep(a.entry.thread, None)?;
                        let judged = crate::spam::weigh(s, id, &a.parsed);
                        if judged.as_ref().is_some_and(|(n, _)| *n >= crate::junk::SURE) {
                            sure.push(id);
                        }
                        s.set_verdict(id, judged.as_ref().map(|(_, why)| why.as_str()))?;
                    }
                }
                Ok(())
            })
            .ok();
        let answers: Vec<String> = (arrived.iter())
            .filter(|a| !self.is_mine(email, &a.parsed.address))
            .flat_map(|a| a.parsed.extra.references.iter().cloned().chain([a.parsed.root.clone(), a.parsed.answers.clone()]))
            .collect();
        if self.store.followed(&answers).unwrap_or(false) {
            self.look_for_unanswered();
        }
        self.asleep = self.store.asleep().unwrap_or_default();
        self.suspects = self.store.verdicts().unwrap_or_default();
        let new: Vec<&Arrived> = arrived.iter().filter(|a| !before.contains_key(&a.entry.id)).collect();
        let ids: Vec<i64> = new.iter().map(|a| a.entry.id).collect();
        if self.prefs.junk != "never" {
            self.auto_junk(&sure);
        }
        self.junk_the_turned_off(&ids);
        // Before the rules, which may archive it.
        self.feed_lists();
        if !ids.is_empty() {
            self.today.looked = 0;
        }
        self.hush(&ids, now());
        self.apply_rules(email, &ids, now());
        self.refresh();
        for a in new {
            if a.entry.seen || a.received <= now() - FRESH {
                continue;
            }
            // Someone new is worth knowing about, even while they wait to be let in.
            let here = self.mail.iter().find(|m| m.id == a.entry.id && (self.held.contains(&m.id) || self.is_after_hours(m, now()) || !self.is_aside(m, now()))).cloned();
            let Some(m) = here else { continue };
            // Some people get through at any hour.
            let hushed = (self.prefs.hushed(rune::LocalTime::at(now() * 1000).hour) || self.is_off_hours(&m.account, now())) && !self.is_important(&m.address) || self.is_after_hours(&m, now());
            // Locked, a notice says that something came and nothing about it.
            if self.lock.on {
                if self.is_news(&m, now()) && !hushed {
                    post_notice(&format!("mail {}", a.entry.id), "New message", "Unlock Letters to read it", a.entry.thread);
                }
                continue;
            }
            if let Some(code) = crate::codes::find(&a.parsed.subject, &a.parsed.body) {
                if self.prefs.copies_codes {
                    self.to_copy = Some(code.clone());
                }
                if self.is_told("codes") {
                    tell_code(&m, &code);
                }
            } else if self.is_news(&m, now()) && !hushed {
                notify(a);
                if let Some(sound) = self.sound_for(&m.address).or_else(|| self.profile_sound(&m.account)) {
                    crate::folk::play(sound);
                }
            }
        }
    }

    pub fn watch(&mut self, address: &str, on: bool) {
        self.store.set_watched(address, on).ok();
        if on && self.handle.is_some() {
            // macOS asks once, the first time.
            rune_notify::request_permission(|_| {});
        }
        self.watched = self.store.watched().unwrap_or_default();
        self.say(&if on {
            format!("You’ll get a notification for mail from {address}")
        } else {
            format!("No more notifications for {address}")
        });
    }

    /// Keeps the account that has just signed in.
    fn signed_in(&mut self, tx: &mut Tx) {
        let Some(t) = self.setup.trying.take() else { return };
        let who = t.who;
        self.store.set_account(&who.email, who.kind, &who.login).ok();
        if who.kind == crate::provider::Kind::Proton {
            let own = |a: &&String| **a != who.email && self.accounts.iter().all(|x| x.email != **a);
            let others: Vec<String> = self.setup.bridge.addresses.iter().filter(own).cloned().collect();
            self.store.set_setting(&format!("aliases {}", who.email), &others.join(" ")).ok();
        }
        self.keep_servers(&who.email);
        let saved = self.creds.write_account(who.kind.service(), &who.email, who.password.as_bytes());
        self.given.borrow_mut().insert(who.email.clone(), who.password.clone());
        let account = Account {
            email: who.email.clone(),
            kind: who.kind,
            login: who.login,
            status: Status::Checking,
            jobs: t.jobs,
            run: t.run,
        };
        match self.accounts.iter_mut().find(|a| a.email == who.email) {
            Some(old) => *old = account,
            None => self.accounts.push(account),
        }
        let first = self.accounts.len() == 1;
        self.setup_done(tx);
        if first {
            self.offer_tour();
        }
        match saved {
            Ok(_) => self.say(&format!("Signed in to {}", who.email)),
            Err(e) => self.say(&format!("The Keychain didn’t save your sign-in: {e}")),
        }
    }

    /// Messages whose place, and whose read mark, wait to be sent. What Gmail says of those is old.
    fn held(&self, account: &str) -> (HashSet<i64>, HashSet<i64>) {
        let mut out = (HashSet::new(), HashSet::new());
        for e in self.store.waiting(account).unwrap_or_default() {
            match e.change {
                c if c.moves() => out.0.insert(e.id),
                _ => out.1.insert(e.id),
            };
        }
        out
    }

    /// Makes a change here, and sends it when it can be.
    pub fn change(&mut self, ids: &[i64], change: Change) {
        if ids.is_empty() {
            return;
        }
        let done = self.store.together(|s| {
            for id in ids {
                match change {
                    Change::Read => s.set_seen(*id, true)?,
                    Change::Unread => s.set_seen(*id, false)?,
                    to => {
                        s.set_inbox(*id, to.to_inbox())?;
                        s.set_gone(*id, matches!(to, Change::Trash | Change::Junk))?;
                        s.set_junk(*id, to == Change::Junk)?;
                    }
                }
                s.wait(*id, change)?;
            }
            Ok(())
        });
        if let Err(e) = done {
            self.say(&format!("Letters couldn’t save that: {e}"));
            return;
        }
        let mut edits: HashMap<String, Vec<Edit>> = HashMap::new();
        for id in ids {
            if let Ok(Some((account, key))) = self.store.place(*id) {
                edits.entry(account).or_default().push(Edit { id: *id, key, change });
            }
        }
        for a in &self.accounts {
            if let (Some(jobs), Some(edits)) = (&a.jobs, edits.remove(&a.email)) {
                jobs.send(Job::Send(edits)).ok();
            }
        }
    }

    pub fn say(&mut self, what: &str) {
        self.say_with(what, Undo::Nothing);
    }

    /// Says that something was done, which can be taken back.
    pub fn done(&mut self, what: &str) {
        self.say_with(what, Undo::Archive);
    }

    pub fn say_with(&mut self, what: &str, undo: Undo) {
        if matches!(undo, Undo::Event | Undo::Freed | Undo::Folder) {
            self.did_own(what, undo);
        }
        self.notice = Some(Notice { text: what.into(), undo, until: None });
    }

    /// Moves messages, notes who did it, and lets it be undone.
    pub fn put(&mut self, ids: Vec<i64>, change: Change, who: &str) {
        self.change(&ids, change);
        let logged = self.store.log(now(), who, change, &ids).unwrap_or_default();
        let did = match change { Change::Trash => "Deleted", Change::Junk => "Junked", _ => "Archived" };
        let what = format!("{did} {}", plural(ids.len(), "message"));
        self.did_move(&if who == "You" { what } else { format!("{who}: {}", what.to_lowercase()) }, logged);
        self.undo.push(Step { ids, change, logged });
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
    }

    /// Works out the lists again from what is kept.
    pub fn refresh(&mut self) {
        self.mail = self.store.inbox().unwrap_or_default();
        self.newest.clear();
        for m in &self.mail {
            let at = self.newest.entry(m.thread).or_insert(m.received);
            *at = m.received.max(*at);
        }
        self.leavable = self.store.leavable().unwrap_or_default();
        self.junk = self.store.junk().unwrap_or_default();
        self.junk_count = self.junk.iter().filter(|m| !self.is_turned_away(&m.address)).map(|m| m.thread).collect::<HashSet<_>>().len();
        self.count_messes();
        self.read_invites();
        self.answer_door();
        self.look_for_code();
        if self.only.as_ref().is_some_and(|o| self.accounts.iter().all(|a| a.email != *o)) {
            self.only = None;
        }

        self.senders = self.correspondents(|a| self.shows(self.only.as_deref(), a));
        if self.sender.as_ref().is_some_and(|s| self.senders.iter().all(|x| x.address != *s)) {
            self.sender = None;
        }
        self.list();
        self.set_menu_bar();
        if self.page == Page::Today {
            self.look_at_today();
        }
    }

    fn correspondents(&self, of: impl Fn(&str) -> bool) -> Vec<Correspondent> {
        let mut senders: HashMap<&str, (usize, &str)> = HashMap::new();
        let now = now();
        for m in (self.mail.iter()).filter(|m| of(&m.account) && !self.is_aside(m, now)) {
            // The newest message gives the name.
            senders.entry(&m.address).or_insert((0, &m.name)).0 += 1;
        }
        let mut senders: Vec<Correspondent> = senders
            .into_iter()
            .map(|(address, (count, name))| Correspondent { address: address.into(), name: name.into(), count })
            .collect();
        senders.sort_by_cached_key(|s| (std::cmp::Reverse(s.count), s.name.to_lowercase()));
        senders
    }

    /// Everyone with mail in any inbox.
    pub fn everyone(&self) -> Vec<Correspondent> {
        self.correspondents(|_| true)
    }

    pub fn is_me(&self, address: &str) -> bool {
        self.accounts.iter().any(|a| [&a.email, &a.login].iter().any(|m| m.eq_ignore_ascii_case(address)))
    }

    /// How many messages are in the inbox and not snoozed, in one account or all.
    pub fn count(&self, account: Option<&str>) -> usize {
        let now = now();
        (self.mail.iter()).filter(|m| self.shows(account, &m.account) && !self.is_aside(m, now)).count()
    }

    /// The same for every account at once, and the accounts on screen together.
    pub fn counts(&self) -> (usize, HashMap<&str, usize>) {
        let now = now();
        // Asked at every frame. There are few accounts, and one message is often from the same one as the last.
        let mut each: Vec<(&str, usize)> = self.accounts.iter().filter(|a| self.shows(None, &a.email)).map(|a| (a.email.as_str(), 0)).collect();
        let mut last = 0;
        for m in &self.mail {
            if each.get(last).is_none_or(|(a, _)| *a != m.account) {
                let Some(i) = each.iter().position(|(a, _)| *a == m.account) else { continue };
                last = i;
            }
            each[last].1 += usize::from(!self.is_aside(m, now));
        }
        (each.iter().map(|(_, n)| n).sum(), each.into_iter().collect())
    }

    /// Whether a message is kept out of the inbox's list, snoozed or suspected.
    pub fn is_aside(&self, m: &Mail, now: i64) -> bool {
        self.is_asleep(m.thread, now) || self.pile_of(m).is_some() || self.is_coming(m, now) || self.suspects.contains_key(&m.id) || self.held.contains(&m.id) || self.is_digested(&m.address) || self.is_after_hours(m, now)
    }

    pub fn suspected(&self) -> usize {
        if self.suspects.is_empty() { 0 } else { self.mail.iter().filter(|m| self.suspects.contains_key(&m.id)).count() }
    }

    pub fn snoozed(&self) -> usize {
        if self.asleep.is_empty() {
            return 0;
        }
        let now = now();
        let threads: HashSet<i64> = self.mail.iter().map(|m| m.thread).filter(|t| self.is_asleep(*t, now)).collect();
        threads.len()
    }

    /// Works out the conversations to list.
    pub fn list(&mut self) {
        self.listed = self.search.text.clone();
        let query = self.listed.trim().to_string();
        if self.everywhere.as_ref().is_some_and(|e| e.words != query) {
            self.everywhere = None;
        }
        // All that's kept here is looked through at each key. The servers are asked only when someone says so.
        let far = !query.is_empty() && self.shelf != Shelf::Junk;
        if self.kin.as_ref().is_some_and(|k| k.query != query) {
            self.kin = None;
        }
        let best: Option<Vec<i64>> = self.kin.as_ref().filter(|_| far).map(|k| self.related(k));
        let most = if self.everywhere.is_some() { 5000 } else { AS_TYPED };
        let found: Option<HashSet<i64>> = (!query.is_empty()).then(|| if let Some(b) = &best { b.iter().copied().collect() } else if far { self.store.search_at(&query, true, most, now()).unwrap_or_default().into_iter().collect() } else { HashSet::new() });
        self.results = match &found {
            Some(_) if self.shelf == Shelf::Junk => Vec::new(),
            // Whole conversations, so one that's opened isn't missing what didn't match.
            Some(ids) if far => self.store.threads_of(&ids.iter().copied().collect::<Vec<_>>()).and_then(|t| self.store.threads(&t)).unwrap_or_default(),
            // One's own category is for keeping things, so it shows what's archived too.
            None if self.shelf.is_wide() => self.on_shelf(),
            None if self.is_kept_sort() => self.sort.map(|s| self.all_in(s)).unwrap_or_default(),
            _ => Vec::new(),
        };
        if let Some(ids) = found.as_ref().filter(|_| far && self.prefs.finds_blocked) {
            let more: Vec<Mail> = self.junk.iter().filter(|m| ids.contains(&m.id) && self.is_turned_away(&m.address)).cloned().collect();
            self.results.extend(more);
        }
        let far = far || ((self.is_kept_sort() || self.shelf.is_wide()) && found.is_none());
        let now = now();
        let pool = if self.shelf == Shelf::Junk { &self.junk } else if far { &self.results } else { &self.mail };
        let inboxed: HashSet<i64> = if self.shelf == Shelf::Archive { self.mail.iter().map(|m| m.thread).collect() } else { HashSet::new() };
        let wanted: HashSet<i64> = (pool.iter())
            .filter(|m| self.shows(self.only.as_deref(), &m.account))
            // What was blocked has a place of its own, and isn't among the junk.
            .filter(|m| self.shelf != Shelf::Junk || self.mess.map_or_else(|| !self.is_turned_away(&m.address), |f| self.mess_of(m) == f))
            .filter(|m| self.sender.as_ref().is_none_or(|s| *s == m.address))
            .filter(|m| self.sort.is_none_or(|s| self.sort_of(m) == Some(s)))
            .filter(|m| match &found {
                None => true,
                Some(_) if self.shelf == Shelf::Junk => {
                    let all = format!("{} {} {} {}", m.name, m.address, m.subject, m.snippet).to_lowercase();
                    query.to_lowercase().split_whitespace().all(|w| all.contains(w))
                }
                Some(f) => f.contains(&m.id),
            })
            // A search finds what's snoozed too.
            .filter(|m| {
                found.is_some()
                    || match self.shelf {
                        Shelf::Inbox => !self.is_aside(m, now),
                        Shelf::Snoozed => self.is_asleep(m.thread, now),
                        Shelf::Coming => self.is_coming(m, now),
                        Shelf::Aside => self.pile_of(m) == Some(Pile::Aside),
                        Shelf::Later => self.pile_of(m) == Some(Pile::Later),
                        Shelf::Suspects => self.suspects.contains_key(&m.id),
                        Shelf::Junk | Shelf::Pins | Shelf::Group => true,
                        Shelf::Sent => self.is_mine(&m.account, &m.address),
                        Shelf::Archive => !inboxed.contains(&m.thread),
                        Shelf::Door => self.held.contains(&m.id),
                        Shelf::Digest => self.is_digested(&m.address) && !self.suspects.contains_key(&m.id),
                    }
            })
            .map(|m| m.thread)
            .collect();
        let mut rows: Vec<Row> = Vec::new();
        let mut tops: Vec<&Mail> = Vec::new();
        let mut at: HashMap<i64, usize> = HashMap::new();
        for m in pool.iter().filter(|m| wanted.contains(&m.thread)) {
            if let Some(i) = at.get(&m.thread) {
                let row = &mut rows[*i];
                row.count += 1;
                row.unread |= !m.seen;
                // A person anywhere in it makes it people's mail.
                if self.tab_of(m) == Tab::People {
                    row.tab = Tab::People;
                }
                // After your own reply, the row still says who you are talking to.
                if self.is_me(&row.address) && !self.is_me(&m.address) {
                    row.name.clone_from(&m.name);
                    row.address.clone_from(&m.address);
                }
                continue;
            }
            at.insert(m.thread, rows.len());
            rows.push(Row {
                thread: m.thread,
                key: format!("t{:x}", m.thread),
                name: m.name.clone(),
                address: m.address.clone(),
                account: m.account.clone(),
                subject: if let Some(n) = self.called.get(&m.thread) { n.clone() } else if m.subject.is_empty() { "No subject".into() } else { m.subject.clone() },
                snippet: m.snippet.clone(),
                received: m.received,
                count: 1,
                unread: !m.seen,
                tab: self.tab_of(m),
                sort: if self.shelf == Shelf::Junk { None } else { self.sort_of(m) },
                back: self.asleep.get(&m.thread).is_some_and(|t| *t <= now),
                under: crate::groups::Under::default(),
                mess: (self.shelf == Shelf::Junk).then(|| self.mess_of(m)),
                pinned: false,
                bits: Vec::new(),
            });
            tops.push(m);
        }
        self.glance(&mut rows, &tops);
        if self.shelf == Shelf::Sent {
            // It says who it went to, and when they last wrote.
            for r in &mut rows {
                let Some(m) = pool.iter().find(|m| m.thread == r.thread && self.is_mine(&m.account, &m.address)) else { continue };
                r.received = m.received;
                if let Some((name, address)) = crate::compose::people(&m.to).ok().and_then(|p| p.into_iter().next()) {
                    r.name = if name.is_empty() { address.clone() } else { name };
                    r.address = address;
                }
            }
        }
        // One that was snoozed comes back to the top, as if it had just come in.
        rows.sort_by_key(|r| std::cmp::Reverse(if r.back { self.asleep[&r.thread].max(r.received) } else { r.received }));
        // By meaning, what fits best comes first.
        if let Some(b) = &best {
            let place: HashMap<i64, usize> = b.iter().enumerate().rev().filter_map(|(i, id)| Some((pool.iter().find(|m| m.id == *id)?.thread, i))).collect();
            rows.sort_by_key(|r| place.get(&r.thread).copied().unwrap_or(usize::MAX));
        }
        // What's pinned stays on top, in whatever order the rest is.
        for r in &mut rows {
            r.pinned = self.pins.contains(&r.thread);
        }
        if self.is_tabbed() {
            self.tab_counts = Tab::EACH.map(|t| rows.iter().filter(|r| t == Tab::All || r.tab == t).count());
            self.count_made(&rows);
            match self.tab {
                Tab::All => {}
                Tab::Mine(i) => match self.prefs.made.get(i).cloned() {
                    Some(m) => {
                        let hits = self.hits_of(&m);
                        rows.retain(|r| self.is_made_of(&m, r, hits.as_ref()));
                    }
                    None => self.tab = Tab::All,
                },
                tab => rows.retain(|r| r.tab == tab),
            }
        }
        self.keep_kinds(&mut rows);
        // What's been read goes under the cover, but for what's pinned or being read now.
        self.covered = 0;
        if self.prefs.cover && self.is_tabbed() && query.is_empty() && self.sender.is_none() && self.sort.is_none() {
            let was = rows.len();
            let open = self.open;
            rows.retain(|r| r.unread || r.pinned || r.back || open == Some(r.thread));
            self.covered = was - rows.len();
        }
        self.arrange(rows);
        let keys: HashSet<&String> = self.rows.iter().map(|r| &r.key).collect();
        self.picked.retain(|k| keys.contains(k));
        if self.slide.as_ref().is_some_and(|s| !keys.contains(&s.key)) {
            self.slide = None;
        }
        let open = self.open.filter(|t| self.pool().iter().any(|m| m.thread == *t));
        if open.is_none() || self.open_ids().len() != self.letters.len() {
            self.open = open;
            self.load();
        }
    }

    /// The mail being looked through: the inbox, or what a wider search found.
    pub fn pool(&self) -> &[Mail] {
        if self.shelf == Shelf::Junk { &self.junk } else if !self.listed.trim().is_empty() || self.is_kept_sort() || self.shelf.is_wide() { &self.results } else { &self.mail }
    }

    /// Whether the list is one of someone's own categories.
    fn is_kept_sort(&self) -> bool {
        self.shelf == Shelf::Inbox && matches!(self.sort, Some(crate::sorts::Sort::Own(_)))
    }

    /// Looks through everything on the servers for what's in the search box.
    pub fn search_everywhere(&mut self) {
        let words = self.search.text.trim().to_string();
        if words.is_empty() || self.accounts.is_empty() {
            return;
        }
        let mut waiting = 0;
        for a in self.accounts.iter().filter(|a| self.shows(self.only.as_deref(), &a.email)) {
            if a.jobs.is_some() && !matches!(a.status, Status::Offline(_)) {
                a.tell(Job::Find(words.clone()));
                waiting += 1;
            }
        }
        let whole = waiting == self.accounts.len() || self.only.is_some() && waiting == 1;
        self.everywhere = Some(Everywhere { words, waiting, whole });
        self.list();
    }

    fn open_ids(&self) -> Vec<i64> {
        let Some(thread) = self.open else { return Vec::new() };
        self.pool().iter().filter(|m| m.thread == thread).map(|m| m.id).collect()
    }

    /// A message with everything it takes to show it or answer it.
    pub fn letter_of(&self, mail: Mail) -> Option<Letter> {
        let (body, attachments) = self.store.body(mail.id).ok()??;
        let code = crate::codes::find(&mail.subject, &body);
        Some(Letter { extra: self.store.extra(mail.id), has_html: self.store.has_html(mail.id), mail, body, attachments, code })
    }

    /// Reads the open conversation, oldest message first.
    pub fn reload(&mut self) {
        self.load();
    }

    pub fn load(&mut self) {
        self.leaves.borrow_mut().clear();
        let mut letters: Vec<Letter> = (self.open_ids().into_iter())
            .filter_map(|id| self.letter_of(self.pool().iter().find(|m| m.id == id)?.clone()))
            .collect();
        letters.reverse();
        if self.prefs.pictures {
            let safe: Vec<i64> = letters.iter().map(|l| l.mail.id).filter(|id| !self.suspects.contains_key(id) && !self.in_junk(*id)).collect();
            self.with_pictures.extend(safe);
        }
        self.webs.retain(|id, _| crate::feeds::is_story(*id) || letters.iter().any(|l| l.mail.id == *id));
        // The window may have turned light or dark since.
        let stale: Vec<i64> = self.webs.iter().filter(|(id, w)| matches!(w, crate::web::Web::Drawn(p) if p.dark != self.wants_dark(**id))).map(|(id, _)| *id).collect();
        stale.iter().for_each(|id| drop(self.webs.remove(id)));
        self.over = None;
        self.mark = None;
        self.made.clear();
        self.has_table = false;
        for l in letters.iter().filter(|l| l.has_html) {
            let Some(page) = self.store.html(l.mail.id) else { continue };
            if crate::web::is_made(&page) {
                self.made.insert(l.mail.id);
            }
            self.has_table = self.has_table || crate::cells::biggest(&page).is_some();
        }
        self.naming = None;
        self.read_again(&letters);
        self.pay_care = letters.iter().filter_map(|l| Some((l.mail.id, self.paying(l)?))).collect();
        self.strange = letters.iter().filter_map(|l| Some((l.mail.id, self.looks_like(&l.mail)?))).collect();
        let looking = self.listed.trim().to_string();
        self.within = if looking.is_empty() { HashMap::new() } else {
            let marks = crate::look::read(&looking, now()).marks();
            letters.iter().filter(|l| !l.attachments.is_empty()).filter_map(|l| Some((l.mail.id, crate::inside::around(&self.store.inside(l.mail.id)?, &marks)?))).collect()
        };
        self.letters = letters;
        self.look_for_visit();
        self.draw_pages();
        self.look_at_day();
    }

    pub fn show(&mut self, thread: i64, tx: &mut Tx) {
        if self.open != Some(thread) {
            tx.scroll_to_instant(READER, 0.0, 0.0);
            tx.animated();
        }
        self.save_writing();
        self.writing = None;
        self.drafts = self.store.drafts().unwrap_or_default();
        self.page = Page::Read;
        self.unpick();
        let turned = self.open != Some(thread);
        if turned {
            self.heads = None;
            self.unrolled.clear();
            self.unquoted.clear();
            self.save_note();
            self.reading_in.renaming = None;
            // Known before the pages are drawn, since folded ones aren't.
            self.open = Some(thread);
            self.fresh = self.open_ids().into_iter().filter(|id| self.pool().iter().any(|m| m.id == *id && !m.seen && !self.is_mine(&m.account, &m.address))).collect();
        }
        self.open = Some(thread);
        self.load();
        self.look_at_hats();
        self.hush_reading();
        // What's on screen, wherever it's kept: junk and what a search finds are read by opening too.
        let unread: Vec<i64> = (self.letters.iter().map(|l| &l.mail))
            .filter(|m| self.prefs.marks_read && !m.seen)
            .map(|m| m.id)
            .collect();
        if !unread.is_empty() {
            self.change(&unread, Change::Read);
            self.refresh();
        }
        if self.is_tabbed()
            && self.rows.iter().all(|r| r.thread != thread)
            && self.mail.iter().any(|m| m.thread == thread)
        {
            self.tab = Tab::All;
            self.list();
        }
        if let Some(row) = self.rows.iter().find(|r| r.thread == thread) {
            tx.scroll_into_view_in(LIST, row.key.clone());
        }
    }

    /// Opens the conversation `by` rows on from the open one, past any that stand for several.
    pub fn step(&mut self, by: isize, tx: &mut Tx) {
        self.stop_pointing();
        let single: Vec<i64> = self.shown_rows().map(|r| r.thread).collect();
        let at = self.open.and_then(|t| single.iter().position(|s| *s == t));
        let to = match at {
            Some(i) => i.saturating_add_signed(by).min(single.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(thread) = single.get(to) {
            self.show(*thread, tx);
        }
    }

    /// The conversation to read once these are gone from the list.
    pub fn after(&self, going: &[i64]) -> Option<i64> {
        let i = self.rows.iter().position(|r| Some(r.thread) == self.open)?;
        let stays = |r: &&Row| !going.contains(&r.thread) && !self.hidden.contains(&r.thread);
        self.rows[i..].iter().find(stays).or_else(|| self.rows[..i].iter().rev().find(stays)).map(|r| r.thread)
    }

    /// The box to search in is over the list, which may be out of sight.
    fn go_find(&mut self, tx: &mut Tx) {
        if self.is_tucked() && self.page == Page::Read {
            self.back_to_list(tx);
        }
        tx.focus("search", false);
    }

    pub fn close_reader(&mut self) {
        self.webs.clear();
        self.over = None;
        self.heads = None;
        self.open = None;
        self.letters.clear();
    }

    /// Turns to another page on the right side.
    pub fn turn_to(&mut self, page: Page, tx: &mut Tx) {
        if self.writing.is_some() {
            self.stop_writing(tx);
        }
        self.page = page;
        self.quick = None;
        self.close_reader();
        tx.blur();
    }

    pub fn shelve(&mut self, shelf: Shelf, tx: &mut Tx) {
        self.shelf = shelf;
        self.mess = None;
        self.only = None;
        self.filter(None, tx);
        self.refresh();
    }

    /// Lists one account's mail, or every one's.
    pub fn choose(&mut self, account: Option<String>, tx: &mut Tx) {
        self.only = account;
        self.shelf = Shelf::Inbox;
        self.recall_kinds();
        self.filter(None, tx);
        self.refresh();
    }

    pub fn filter(&mut self, address: Option<String>, tx: &mut Tx) {
        self.sender = address;
        self.sort = None;
        self.unpick();
        self.close_reader();
        if self.page != Page::Write {
            self.page = Page::Read;
        }
        self.list();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
        tx.blur();
        tx.animated();
        self.lists_shown += 1;
    }

    /// Takes conversations out of the inbox. They stay in the archive.
    pub fn archive(&mut self, threads: &[i64], tx: &mut Tx) {
        self.go(threads, Change::Archive, tx);
    }

    /// Moves conversations out: to the archive, the trash or the spam folder.
    pub fn go(&mut self, threads: &[i64], change: Change, tx: &mut Tx) {
        if self.shelf == Shelf::Junk {
            if change == Change::Trash {
                self.trash_junk(threads, tx);
            }
            return;
        }
        let threads: HashSet<i64> = threads.iter().copied().collect();
        // Only what's in the inbox can be archived. What a search found can go to the trash too.
        let from = if change == Change::Trash { self.pool() } else { &self.mail };
        let ids: Vec<i64> = from.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.id).collect();
        if ids.is_empty() {
            return;
        }
        // Reading goes on with the conversation after the one that went.
        let going: Vec<i64> = threads.iter().copied().collect();
        let next = self.open.filter(|t| threads.contains(t)).and_then(|_| self.after(&going));
        self.put(ids, change, "You");
        for t in &threads {
            self.store.set_asleep(*t, None).ok();
        }
        self.asleep = self.store.asleep().unwrap_or_default();
        self.refresh();
        let n = plural(threads.len(), "conversation");
        let what = match change {
            Change::Trash => format!("Moved {n} to the trash"),
            Change::Junk => format!("Moved {n} to junk"),
            _ => format!("Archived {n}"),
        };
        self.say_with(&what, Undo::Archive);
        self.sound(if self.mail.is_empty() { "Glass" } else { "Tink" });
        if let Some(next) = next.filter(|_| self.prefs.after == "next") {
            self.show(next, tx);
        }
    }

    /// Moves what's picked, or the open conversation, to the trash.
    pub fn delete(&mut self, tx: &mut Tx) {
        let threads = self.meant();
        self.unpick();
        self.go(&threads, Change::Trash, tx);
    }

    /// Archives single messages for an agent, as one step to undo. Returns how many there were.
    pub fn archive_messages(&mut self, ids: &[i64]) -> usize {
        let ids: Vec<i64> = self.mail.iter().map(|m| m.id).filter(|id| ids.contains(id)).collect();
        if !ids.is_empty() {
            self.put(ids.clone(), Change::Archive, "An agent");
            self.refresh();
            self.say_with(&format!("An agent archived {}", plural(ids.len(), "message")), Undo::Archive);
        }
        ids.len()
    }

    /// Archives what's picked, or the open conversation.
    pub fn archive_open(&mut self, tx: &mut Tx) {
        let threads = self.meant();
        self.unpick();
        self.archive(&threads, tx);
    }

    /// Archives everything listed.
    /// The conversations listed that are still in the inbox. A search lists others too.
    pub fn listed_in_inbox(&self) -> Vec<i64> {
        self.rows.iter().map(|r| r.thread).filter(|t| self.newest.contains_key(t)).collect()
    }

    pub fn archive_listed(&mut self, tx: &mut Tx) {
        let all = self.listed_in_inbox();
        self.archive(&all, tx);
    }

    /// Takes back a move by its number in the log.
    pub fn take_back_move(&mut self, logged: i64, tx: &mut Tx) -> bool {
        let Some(i) = self.undo.iter().position(|s| s.logged == logged) else { return false };
        let step = self.undo.remove(i);
        self.reverse(&step.ids, step.change, step.logged);
        let ids = step.ids;
        self.refresh();
        self.notice = None;
        let back: HashSet<i64> = ids.iter().copied().collect();
        // Opening it marks it read, so one that wasn't is only put back.
        let thread = self.mail.iter().find(|m| back.contains(&m.id) && m.seen).map(|m| m.thread);
        if let Some(t) = thread.filter(|t| ids.len() == 1 && self.rows.iter().any(|r| r.thread == *t)) {
            self.show(t, tx);
        }
        true
    }

    /// Takes a move back, and what it taught the spam filter.
    fn reverse(&mut self, ids: &[i64], change: Change, logged: i64) {
        self.brought_back(ids);
        self.store.spare(ids).ok();
        self.change(ids, change.back());
        self.store.set_undone(logged).ok();
        if change == Change::Junk {
            let mine = self.store.logged().unwrap_or_default().iter().any(|l| l.n == logged && l.who == crate::junk::FILTER);
            if mine {
                // The filter was wrong, which is worth learning from.
                self.learn(ids, false, 1);
            } else {
                self.learn(ids, true, -1);
            }
        }
    }

    /// Takes back one line of the activity.
    /// What's been done since midnight and can still be undone: by you alone, or by anything.
    pub fn done_today(&self, only_you: bool) -> Vec<i64> {
        let t = rune::LocalTime::at(now() * 1000);
        let midnight = now() - i64::from(t.hour * 3600 + t.minute * 60 + t.second);
        let moves = |c: Change| matches!(c, Change::Archive | Change::Trash | Change::Junk);
        self.activity.iter().filter(|l| l.at >= midnight && !l.undone && moves(l.change) && (!only_you || l.who == "You")).map(|l| l.n).collect()
    }

    /// Takes back a whole day, newest first.
    pub fn undo_today(&mut self, only_you: bool) {
        self.activity = self.store.logged().unwrap_or_default();
        let all = self.done_today(only_you);
        for n in &all {
            self.undo_logged(*n);
        }
        self.say(&format!("Took back {} from today", plural(all.len(), "move")));
    }

    pub fn undo_logged(&mut self, n: i64) {
        let Some(l) = self.activity.iter().find(|l| l.n == n && !l.undone).cloned() else { return };
        self.undo.retain(|s| s.logged != n);
        self.forget_move(n);
        self.reverse(&l.ids, l.change, n);
        self.activity = self.store.logged().unwrap_or_default();
        self.refresh();
        self.say(&format!("{} back in the inbox", plural(l.ids.len(), "message")));
    }

    /// Puts messages back in the inbox.
    pub fn unarchive(&mut self, ids: &[i64]) {
        self.brought_back(ids);
        self.store.spare(ids).ok();
        self.change(ids, Change::Unarchive);
        self.refresh();
    }

    /// Whether the open conversation is out of the inbox.
    pub fn open_is_archived(&self) -> bool {
        self.open.is_some_and(|t| self.mail.iter().all(|m| m.thread != t))
    }

    /// Puts the open conversation back in the inbox.
    pub fn move_to_inbox(&mut self) {
        if let Some(t) = self.open.filter(|t| self.junk.iter().any(|m| m.thread == *t)) {
            return self.rescue(&[t]);
        }
        let ids = self.open_ids();
        self.unarchive(&ids);
        self.say("Moved to the inbox");
    }

    pub fn mark_unread(&mut self) {
        if !self.picked.is_empty() {
            let threads = self.meant();
            return self.mark(&threads, false);
        }
        let last = self.letters.last().map(|l| l.mail.id);
        self.open = None;
        self.letters.clear();
        self.change(last.as_slice(), Change::Unread);
        self.refresh();
        let ids: Vec<i64> = last.into_iter().collect();
        self.did("Marked as unread", move |s, _| {
            s.change(&ids, Change::Read);
            s.refresh();
        });
    }

    /// The account the open conversation is in.
    pub fn open_account(&self) -> Option<&Account> {
        let account = &self.letters.last()?.mail.account;
        self.accounts.iter().find(|a| a.email == *account)
    }

    /// The open conversation's mail service, which can reply to it and show its pictures. Gmail
    /// can be sent to the conversation itself. iCloud can only be sent to its inbox.
    pub fn open_on_web(&self, tx: &mut Tx) {
        let (Some(a), Some(last)) = (self.open_account(), self.letters.last()) else { return };
        let url = match a.kind {
            Kind::Google => {
                format!("https://mail.google.com/mail/?authuser={}#all/{}", a.email, last.mail.link)
            }
            Kind::Apple => "https://www.icloud.com/mail/".into(),
            k @ (Kind::Proton | Kind::Other) => k.inbox(&a.email),
        };
        tx.open_url(&url).ok();
    }

    /// Whether something can be done now, so menus only offer what can.
    /// Whether the app a command needs is on this Mac.
    pub fn fits(&self, id: &str) -> bool {
        self.here.fits(id, self.can_ask(), self.prefs.gist_here) && (!self.practice || crate::practice::fits(id)) && (id != "practice" || !self.practice)
    }

    pub fn can(&self, id: &str) -> bool {
        if !self.fits(id) {
            return false;
        }
        let reading = self.page == Page::Read && self.open.is_some() && self.picked.is_empty();
        let meant = self.page == Page::Read && (self.open.is_some() || !self.picked.is_empty());
        match id {
            "reply" | "reply-all" | "forward" | "gist" | "person" | "to-board" | "to-event" | "sort" | "fix" | "source" | "eml" | "headers" | "details" | "web" | "clean" | "aloud" | "note" | "call" | "translate" => reading,
            "archive" => meant && !self.open_is_archived(),
            "delete" | "block-gone" | "snooze" | "read" | "unread" | "mute" | "pin" | "aside" | "later" => meant,
            "show-aside" => self.in_pile(Pile::Aside) > 0,
            "show-later" | "answer-all" => self.in_pile(Pile::Later) > 0,
            "spam" => meant && !self.is_among_junk(),
            "not-spam" => meant && self.is_among_junk(),
            "unsubscribe" => reading && self.open.is_some_and(|t| self.can_leave(t)),
            "look" => reading && self.letters.iter().any(|l| !l.attachments.is_empty()),
            "copy-code" => self.code.is_some() || (reading && self.letters.iter().any(|l| l.code.is_some())),
            "attach" | "dictate" | "send" | "send-later" => self.writing.is_some(),
            // Asked at every frame, so it stops at the first that is.
            "archive-all" => self.page == Page::Read && self.shelf == Shelf::Inbox && self.rows.iter().any(|r| self.newest.contains_key(&r.thread)),
            "undo-archive" => self.can_undo(),
            "together" => self.picked.len() > 1,
            "copy-table" => reading && self.has_table,
            "hours-end" => self.is_focused(now()),
            "focus" => self.alone || reading || self.page == Page::Write,
            _ => true,
        }
    }

    /// Whether what's open is junk, or thought to be.
    fn is_among_junk(&self) -> bool {
        matches!(self.shelf, Shelf::Junk | Shelf::Suspects) || self.letters.last().is_some_and(|l| self.suspects.contains_key(&l.mail.id) || self.in_junk(l.mail.id))
    }

    /// Brings the menu bar up to date with what can be done.
    fn set_menus(&mut self) {
        const DEPENDS: [&str; 45] = ["dictate", "fix", "source", "eml", "to-event", "hours-end",
            "reply", "reply-all", "forward", "gist", "person", "to-board", "sort", "headers", "web", "archive", "delete", "snooze", "read", "unread", "mute",
            "pin", "spam", "not-spam", "unsubscribe", "look", "copy-code", "attach", "send", "send-later", "archive-all", "undo-archive", "focus", "clean", "aloud", "note", "call", "block-gone", "together", "copy-table", "translate", "aside", "later", "show-aside", "show-later",
        ];
        let now = DEPENDS.iter().enumerate().fold(0_u64, |bits, (i, id)| if self.can(id) { bits | 1 << i } else { bits });
        if now == self.menus {
            return;
        }
        self.menus = now;
        if let Some(handle) = self.handle.clone().filter(|_| !cfg!(test)) {
            handle.set_menu(crate::menus(|id| self.can(id), |m| { let w = format!("mac-{m}"); self.kept_way(&w).is_some().then(|| self.way_of(&w)) }, |id| self.prefs.menu_keys.get(id).cloned())).ok();
        }
    }

    pub fn command(&mut self, id: &str, tx: &mut Tx) {
        tx.animated();
        // Choosing something from a menu is instead of the wheel.
        self.wheel = None;
        // Locked, the menus don't do anything but unlock.
        if self.lock.on {
            return self.unlock();
        }
        // The menus stay usable while setup covers the mail, but they mustn't act on it unseen.
        if self.setting_up() && id != "add-account" {
            return;
        }
        // The key for a board makes words bold while writing.
        if !self.fits(id) && !(id == "to-board" && self.is_writing()) {
            return;
        }
        match id {
            "check" => {
                self.check();
                self.ring(crate::ring::Ring::Looks);
            }
            "archive" => self.archive_open(tx),
            "read" => {
                let threads = self.meant();
                self.mark(&threads, true);
            }
            "pick-all" => self.pick_all(tx),
            "unpick" => self.unpick(),
            "archive-all" => self.archive_listed(tx),
            "undo-archive" => self.undo(tx),
            "unread" => self.mark_unread(),
            "write" => self.write_new(tx),
            "reply" => self.reply(false, tx),
            "reply-all" => self.reply(true, tx),
            // While writing, these two mean what they do everywhere else.
            "send" if self.jot.front => self.send_jot(tx),
            "jot" => self.open_jot(tx),
            "to-board" | "bold" if self.is_writing() => self.put_mark(crate::md::Mark::Bold, tx),
            "person" | "italic" if self.is_writing() => self.put_mark(crate::md::Mark::Italic, tx),
            "looks" => {
                if let Some(w) = &mut self.writing {
                    w.looks = !w.looks;
                    if w.looks {
                        tx.blur();
                    } else {
                        tx.focus("body", false);
                    }
                }
            }
            "send" if self.quick.is_some() => self.send_quick(tx),
            "send" => self.send(tx),
            "stop-writing" => self.stop_writing(tx),
            "to-inbox" => self.move_to_inbox(),
            "unsubscribe" => self.unsubscribe(tx),
            "everywhere" => self.search_everywhere(),
            "drafts" => self.turn_to(Page::Drafts, tx),
            "rules" => self.open_settings_at(crate::settings::Pane::Rules, tx),
            "new-rule" => self.edit_rule(Rule::default(), tx),
            "new-list" => self.edit_list(List::default(), tx),
            "today" | "brief" | "ask" | "unanswered" => self.open_today(tx),
            "pass" => self.start_pass(tx),
            "files" => self.open_files_page(tx),
            "details" => if let Some(id) = self.letters.last().map(|l| l.mail.id) { self.show_facts(id) },
            "headers" => {
                if let Some(id) = self.letters.last().map(|l| l.mail.id) {
                    self.show_heads(id);
                }
            }
            "live" => {
                self.live = true;
                self.open_settings_at(crate::settings::Pane::Activity, tx);
            }
            "activity" => {
                self.live = false;
                self.open_settings_at(crate::settings::Pane::Activity, tx);
                self.activity = self.store.logged().unwrap_or_default();
            }
            "delete" => self.delete(tx),
            "block-gone" => {
                let threads = self.meant();
                self.block_senders(&threads, tx);
            }
            "suspects" => self.shelve(Shelf::Suspects, tx),
            "door" => self.shelve(Shelf::Door, tx),
            "gate" => self.open_gate(tx),
            "quit" => self.open_quit(HashSet::new(), tx),
            "seek-event" => self.seek_event(tx),
            "focus" => self.alone = !self.alone && matches!(self.page, Page::Read | Page::Write),
            "lock" => {
                self.lock_now();
            }
            "earlier" => self.show_earlier(tx),
            "templates" => self.template_menu(tx),
            "keep-template" => self.keep_template(),
            "blanks" => self.open_blanks(tx),
            "digest" => self.shelve(Shelf::Digest, tx),
            "clear-digest" => self.clear_digest(None),
            "mute" => {
                let threads = self.meant();
                if !threads.is_empty() {
                    self.mute(&threads, tx);
                }
            }
            "look" => self.quick_look(),
            "sort" => {
                if let Some(m) = self.letters.last().map(|l| l.mail.clone()) {
                    let at = format!("sort-{:x}", m.id);
                    tx.popup_menu(crate::sorts::whole_menu(self, &m), at.as_str(), move |s: &mut App, picked, tx| {
                        if let Some(p) = picked {
                            crate::sorts::picked(s, &m, p, tx);
                        }
                    });
                }
            }
            "subs" => self.open_subs(tx),
            "ai" => self.open_ai(tx),
            "facts" => {
                self.open_ai(tx);
                self.mind.tab = crate::mind::Tab::Facts;
                tx.focus("fact", false);
            }
            "road" => self.open_road(tx),
            "clips" => self.open_clips(tx),
            "issue" => self.open_issue(tx),
            "week" => self.open_week(tx),
            "room" => self.open_room(tx),
            "folk" => self.open_folk(tx),
            "projects" => self.open_projects(tx),
            "agenda" => self.open_agenda(tx),
            "offer-times" => self.offer_times(),
            "find-time" => self.find_time(tx),
            "to-event" => self.event_from_mail(tx),
            "trips" => self.open_trips(tx),
            "feeds" => self.open_feeds(tx),
            "money" => self.open_purse(self.purse.tab, tx),
            "dev" => self.open_dev(self.dev.tab, tx),
            "suggest" => self.open_wish(tx),
            "privacy" => self.open_guard(self.guard.tab, tx),
            "breaches" => self.open_guard(crate::guard::Tab::Breaches, tx),
            "company-addresses" => self.open_guard(crate::guard::Tab::Addresses, tx),
            "hidden" => self.turn_shut(tx),
            "dev-apps" => self.open_dev(crate::dev::Tab::Apps, tx),
            "dev-mail" => self.open_dev(crate::dev::Tab::Domains, tx),
            "dev-terminal" => self.open_dev(crate::dev::Tab::Terminal, tx),
            "folders" => self.open_places(None, tx),
            "links" => self.open_links(tx),
            "related" => self.look_related(),
            "next-profile" => self.next_profile(tx),
            "dictate" => self.dictate(),
            "talk" => self.talk(tx),
            "scripts" => self.open_scripts(),
            "be-default" => self.be_default(),
            "tune" => {
                self.command("ai", tx);
                self.mind.tab = crate::mind::Tab::Tune;
            }
            "fix" => {
                if let Some(id) = self.letters.last().map(|l| l.mail.id) {
                    self.fix_with_claude(id, tx);
                }
            }
            what @ ("source" | "eml") => {
                if let Some(id) = self.letters.last().map(|l| l.mail.id) {
                    self.fetch_files(id, if what == "source" { crate::files::Want::Source } else { crate::files::Want::Eml });
                }
            }
            "hours-1" => self.focus_until(now() + 3600),
            "hours-2" => self.focus_until(now() + 7200),
            "hours-end" => self.end_focus(),
            "week-beside" => {
                let on = !self.prefs.strip;
                self.prefer(|p| p.strip = on, tx);
                self.agenda.looked = 0;
                self.look_ahead(now());
                if on && !self.uses_calendar() {
                    self.open_agenda(tx);
                } else if on && self.space.get().0 < crate::agenda::ROOM {
                    self.say("Make the window wider to see your week beside your mail");
                }
            }
            "sweep" | "power" => self.start_sweep(id == "sweep", tx),
            "cover" => {
                let on = !self.prefs.cover;
                self.prefer(|p| p.cover = on, tx);
                self.list();
                self.say(if on { "What you’ve seen is covered" } else { "The cover is off" });
            }
            "coming" => self.shelve(Shelf::Coming, tx),
            "together" => {
                let threads = self.meant();
                self.read_together(&threads, tx);
            }
            "copy-table" => self.copy_table(tx),
            "translate" => self.translate(),
            "wheel" => self.wheel_here(tx),
            "clean" => self.toggle_clean(),
            "aloud" => self.read_aloud(),
            "note" => self.edit_note(tx),
            "call" => self.edit_name(tx),
            "help" | "tutorials" => self.open_help(tx),
            "practice" => self.start_practice(tx),
            "side-next" => self.next_side(tx),
            "wiggle" => self.start_wiggle(tx),
            "join-next" => self.join_next(tx),
            "blocked" => self.open_mess(Some(crate::mess::Mess::Blocked), tx),
            "keys" => self.open_settings_at(crate::settings::Pane::Keys, tx),
            "person" => {
                // The other side of the conversation, even when the last word was one's own.
                let who = self.letters.iter().rev().map(|l| &l.mail).find(|m| !self.is_mine(&m.account, &m.address)).map(|m| m.address.clone());
                if let Some(who) = who {
                    self.open_person(&who, tx);
                }
            }
            "to-board" => {
                if let Some(id) = self.letters.last().map(|l| l.mail.id) {
                    self.to_board(id, "more".into());
                }
            }
            "junk" => self.open_junk(tx),
            "group" => self.toggle_groups(tx),
            "fold-all" => self.fold_all(true, tx),
            "unfold-all" => self.fold_all(false, tx),
            "spam" => {
                let threads = self.meant();
                self.report_spam(&threads, tx);
            }
            "not-spam" => {
                let threads = self.meant();
                self.not_spam(&threads);
            }
            "forward" => self.forward(tx),
            "write-for-me" => self.write_for_me(),
            "bar" => self.open_bar(tx),
            "settings" => self.open_settings(tx),
            "logos" => {
                let on = !self.has_logos();
                self.store.set_setting("logos", if on { "on" } else { "off" }).ok();
                self.look_for_logos();
            }
            "copy-code" => {
                let open = self.letters.last().and_then(|l| Some((l.mail.id, l.code.clone()?)));
                match self.code.as_ref().map(|c| (c.id, c.code.clone())).or(open) {
                    Some((id, code)) => self.copy_code(id, &code, tx),
                    None => self.say("No sign-in code has come lately"),
                }
            }
            "snooze" => crate::ui::ask_when(self, tx),
            "photos" => self.use_photos(!self.has_photos()),
            "contacts-on" => self.use_contacts(!self.uses_contacts()),
            "send-later" => crate::ui::ask_when_to_send(self, tx),
            "own-window" => self.open_desk(tx),
            "attach" => self.attach(tx),
            "make-brief" => self.make_brief(),
            "news" => {
                self.updates.since = None;
                self.open_news(tx);
            }
            "look-for-update" => self.look_for_update(true),
            "update" => self.open_news(tx),
            "put-in-update" => self.put_in_update(),
            "gist" => self.make_gist(),
            "pin" => {
                if let Some(t) = self.open {
                    self.pin(t);
                }
            }
            "snoozed" => self.shelve(Shelf::Snoozed, tx),
            "show-aside" => self.shelve(Shelf::Aside, tx),
            "show-later" => self.shelve(Shelf::Later, tx),
            "pins" => self.shelve(Shelf::Pins, tx),
            "sent" => self.open_sent(tx),
            "kept" => self.shelve(Shelf::Archive, tx),
            "trash" => {
                self.room.tab = crate::room::Tab::Trash;
                self.open_room(tx);
            }
            "answer-all" => self.answer_all(tx),
            "aside" | "later" => {
                let threads = self.meant();
                self.to_pile(&threads, if id == "aside" { Pile::Aside } else { Pile::Later }, tx);
            }
            "tab-people" | "tab-invites" | "tab-rest" | "tab-all" => {
                self.turn_tab(Tab::of(id).unwrap_or_default(), tx);
            }
            "background" => self.set_background(!self.background),
            "web" => self.open_on_web(tx),
            "search" => self.go_find(tx),
            "inbox" => self.choose(None, tx),
            "add-account" => self.add_account(tx),
            other => {
                if let Some(pane) = other.strip_prefix("settings-").and_then(crate::settings::pane_of) {
                    self.open_settings_at(pane, tx);
                }
            }
        }
    }

    pub fn set_background(&mut self, on: bool) {
        match crate::background::set(on) {
            Ok(()) if on => self.say("Letters will look in every 5 minutes while it’s closed"),
            Ok(()) => self.say("Letters won’t run while it’s closed"),
            Err(e) => self.say(&format!("That didn’t work: {e}")),
        }
        self.background = crate::background::is_on();
    }

    /// Keys pressed anywhere but in a text field.
    pub fn key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        // Keys do things at once. What moves only shows where it went.
        tx.animated();
        if self.lock.on {
            if matches!(e.key, Key::Enter) {
                self.unlock();
            }
            return true;
        }
        if self.setting_up() {
            return false;
        }
        if self.wish.is_some() {
            // The rest is typed into it.
            if e.key == Key::Escape {
                self.wish = None;
                return true;
            }
            return false;
        }
        if self.wary.is_some() {
            match e.key {
                Key::Escape | Key::Enter => self.wary = None,
                _ => {}
            }
            return true;
        }
        if self.bar.is_some() {
            return self.bar_key(&e.key, tx);
        }
        if self.wheel_key(e, tx) {
            return true;
        }
        if self.slash_key(&e.key, tx) {
            return true;
        }
        if e.key == Key::Escape && self.naming.take().is_some() {
            tx.blur();
            return true;
        }
        if e.key == Key::Escape && self.wiggle.take().is_some() {
            return true;
        }
        if e.key == Key::Escape && self.quick.take().is_some() {
            tx.blur();
            return true;
        }
        if self.page == Page::Agenda && e.key == Key::Escape && self.agenda.adding.is_none() && (self.agenda.finding.take().is_some() || self.agenda.seek.take().is_some() || self.leave_event()) {
            tx.blur();
            return true;
        }
        if tx.text_focused() {
            return false;
        }
        let Some(meant) = self.as_it_came(e) else { return true };
        let e = &meant;
        if matches!(&e.key, Key::Text(t) if t == "?") {
            self.open_help(tx);
            return true;
        }
        if matches!(e.key, Key::Command('z')) {
            self.undo(tx);
            return true;
        }
        if self.page == Page::Gate {
            return self.gate_key(e, tx);
        }
        if self.page == Page::Folk && !e.mods.shift && self.book.edit.is_none() {
            match &e.key {
                Key::Down => return { self.step_person(1, tx); true },
                Key::Up => return { self.step_person(-1, tx); true },
                Key::Text(t) if t == "j" => return { self.step_person(1, tx); true },
                Key::Text(t) if t == "k" => return { self.step_person(-1, tx); true },
                Key::Escape if !self.book.several.is_empty() => return { self.book.several.clear(); true },
                Key::Escape if self.book.brought.take().is_some() => return true,
                Key::Command('f') => return { tx.focus("book-find", true); true },
                Key::Text(t) if t == "/" => return { tx.focus("book-find", true); true },
                Key::Text(t) if t == "e" && self.book.picked.is_some() && self.book.several.is_empty() => return { let k = self.book.picked.clone(); self.edit_card(k.as_deref(), tx); true },
                Key::Text(t) if t == "s" && self.book.picked.is_some() && self.book.several.is_empty() => return { let k = self.book.picked.clone().unwrap_or_default(); let on = !self.is_star(&k); self.star(&[k], on); true },
                Key::Text(t) if t == "x" && self.book.picked.is_some() && self.book.several.is_empty() => return { let k = self.book.picked.clone().unwrap_or_default(); self.book.several.insert(k.clone()); self.book.anchor = Some(k); true },
                Key::Escape if self.book.picked.is_some() || (self.book.home && self.is_slim()) => return { (self.book.picked, self.book.home) = (None, false); true },
                _ => {}
            }
        }
        if self.page == Page::Folk && e.key == Key::Escape && self.book.edit.is_some() {
            self.may_leave(None);
            return true;
        }
        if self.page == Page::Agenda && self.agenda_key(e, tx) {
            return true;
        }
        if self.page == Page::Feeds && self.story_key(e, tx) {
            return true;
        }
        if self.page == Page::Sweep && self.sweep_key(e, tx) {
            return true;
        }
        if self.page == Page::Pass && self.pass_key(e, tx) {
            return true;
        }
        if !matches!(self.page, Page::Today | Page::Pass | Page::Files | Page::News | Page::Person | Page::Subs | Page::Ai | Page::Gate | Page::Road | Page::Help | Page::Clips | Page::Issue | Page::Together | Page::Week | Page::Sweep | Page::Room | Page::Folk | Page::Plans | Page::Agenda | Page::Trips | Page::Feeds | Page::Purse | Page::Dev | Page::Places | Page::Guard | Page::Quit) && (!e.mods.shift || matches!(e.key, Key::Text(_))) {
            if self.aim_key(e, tx) {
                return true;
            }
        }
        match &e.key {
            Key::Down if e.mods.shift => self.pick_step(1, tx),
            Key::Up if e.mods.shift => self.pick_step(-1, tx),
            Key::Down => self.step(1, tx),
            Key::Up => self.step(-1, tx),
            Key::Command(c) if *c == 'c' && self.mark.is_some() => self.copy_mark(tx),
            Key::Escape if self.mark.is_some() => self.mark = None,
            Key::Command(c) if *c == 'a' => self.pick_all(tx),
            Key::Escape if !self.picked.is_empty() => self.unpick(),
            Key::Command(c) if *c == 'z' => self.undo(tx),
            Key::Escape if self.naming.is_some() => self.naming = None,
            Key::Escape if self.preview.is_some() => {
                self.stop_looking();
            }
            Key::Escape if self.is_aslide() => self.slide_back(),
            Key::Escape if self.beside().is_some() => self.close_beside(),
            Key::Escape if self.alone => self.alone = false,
            Key::Escape if self.is_tucked() && self.page != Page::Write => self.back_to_list(tx),
            Key::Escape if self.is_narrowed() => self.every_kind(tx),
            Key::Escape if self.sender.is_some() => self.filter(None, tx),
            Key::Backspace | Key::Delete => self.delete(tx),
            Key::Text(t) => match t.as_str() {
                "j" => self.step(1, tx),
                "k" => self.step(-1, tx),
                "e" => self.archive_open(tx),
                "z" => self.undo(tx),
                "u" => self.mark_unread(),
                "#" => self.delete(tx),
                "!" => self.command("spam", tx),
                "D" => self.command("block-gone", tx),
                "U" => {
                    let threads = self.meant();
                    self.leave_threads(&threads, tx);
                }
                "f" => self.forward(tx),
                "r" => self.reply(false, tx),
                "a" => self.reply(true, tx),
                "c" => self.write_new(tx),
                "s" => crate::ui::ask_when(self, tx),
                "o" => self.open_on_web(tx),
                "g" => self.toggle_groups(tx),
                "t" => self.open_today(tx),
                "p" => self.start_pass(tx),
                "h" => self.command("headers", tx),
                "I" => self.command("details", tx),
                "." => self.command("pin", tx),
                "m" => self.command("gist", tx),
                "b" => self.command("to-board", tx),
                "i" => self.command("person", tx),
                "n" if self.is_junky() => self.command("not-spam", tx),
                "n" => self.command("mute", tx),
                "d" => self.command("aside", tx),
                "q" => self.command("later", tx),
                "l" => self.command("sort", tx),
                "v" => self.command("clean", tx),
                "y" => self.command("note", tx),
                "w" => self.wheel_here(tx),
                "x" => self.menu_here(tx),
                "J" => self.join_next(tx),
                " " => self.command("look", tx),
                "/" => self.go_find(tx),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// Whether to let someone go on typing before searching. Only where searching takes long enough to be felt,
    /// with a great deal of mail.
    fn still_typing(&mut self, clock: f64, tx: &mut Tx) -> bool {
        const PAUSE: f64 = 0.18;
        if self.search_took < 0.03 || self.search.text.trim().is_empty() {
            return false;
        }
        if self.typing.0 != self.search.text {
            self.typing = (self.search.text.clone(), clock);
        }
        let wait = clock - self.typing.1 < PAUSE;
        if wait {
            tx.wake_at_unix(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) + 190);
        }
        wait
    }

    /// Keeps the list to the search, and takes the notice down when its time is up.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if let Some(code) = self.to_copy.take() {
            tx.copy(&code);
            self.say(&format!("Copied {}, which just came", crate::codes::spaced(&code)));
        }
        let typed = self.search.text != self.listed && !self.still_typing(clock, tx);
        if typed {
            let at = std::time::Instant::now();
            self.list();
            // One quick search doesn't mean the next will be, with this much mail.
            self.search_took = if self.much { 1.0 } else { at.elapsed().as_secs_f64() };
            tx.scroll_to_instant(LIST, 0.0, 0.0);
        }
        if self.writing.is_some() {
            self.save_writing();
        }
        let time = self.poll_time(tx);
        let ended = self.poll_notice(clock, tx);
        let dealt = self.poll_deck(clock, tx);
        let left = self.poll_flight(clock, tx);
        let toured = self.poll_tour(clock, tx);
        let swept = self.poll_sweep(clock, tx);
        let read = self.read_later(tx) | self.poll_book(tx) | self.poll_rest() | self.look_with();
        self.set_menus();
        read || typed || ended || time || dealt || left || toured || swept
    }

    /// Wakes the snoozed, sends what has waited, and says when to look again.
    pub fn poll_time(&mut self, tx: &mut Tx) -> bool {
        let now = now();
        let mut changed = false;
        if now != self.looked {
            let woke = |at: i64| self.asleep.values().any(|t| *t <= now && *t > at);
            if self.looked > 0 && (woke(self.looked) || self.is_delivered(self.looked, now)) {
                changed = true;
            }
            self.looked = now;
            self.share_if_due(now);
            // One of the apps Letters works with may have been put on this Mac, or taken off.
            if self.here_at.is_some_and(|at| now - at >= 60) {
                self.here_at = Some(now);
                let here = crate::here::Here::look();
                changed |= here != self.here;
                self.here = here;
            }
            if self.next_unanswered.is_some_and(|d| d <= now) {
                self.look_for_unanswered();
                changed = true;
            }
            changed |= self.focus_if_over(now);
            changed |= self.come_to_rest(now, tx);
            if self.code.as_ref().is_some_and(|c| c.at + crate::codes::LASTS <= now) {
                self.code = None;
                changed = true;
            }
            let had = self.outbox.len();
            self.post(now);
            if self.outbox.len() < had {
                self.ring(crate::ring::Ring::Went);
            }
            changed |= had != self.outbox.len();
            if now - self.cleared > 900 {
                self.cleared = now;
                changed |= self.clear_invites(now) > 0;
                changed |= self.clear_codes(now) > 0;
                changed |= self.clear_expired(now) > 0;
                self.back_up_if_due();
                self.next_inside();
                self.offline_if_due(now);
                self.breaches_if_due(now);
                self.feeds_if_due();
                if self.handle.is_some() && !self.book.read {
                    self.read_book();
                }
            }
            if now % 60 == 0 || self.looked == 0 {
                self.spotlight_if_due();
            }
            if self.handle.is_some() {
                self.tell_bills();
                self.tell_days();
                self.tell_trials();
                self.follow_up_if_wanted();
                self.look_ahead(now);
                self.tell_meetings(now);
                // What's next shows while nothing is open, so it's kept up with new mail.
                if self.page == Page::Read && self.open.is_none() && self.shelf == Shelf::Inbox && self.today.looked == 0 {
                    self.look_at_today();
                    self.list();
                }
                self.tell_promises(now);
                self.brief_if_due(now);
                self.update_if_due(now);
            }
        }
        if changed {
            self.refresh();
        }
        let next = self.asleep.values().filter(|t| **t > now).chain(self.outbox.iter().map(|(_, t)| t)).chain(&self.next_unanswered).copied().chain(self.code.as_ref().map(|c| c.at + crate::codes::LASTS)).chain(self.hours.on.map(|(_, to)| to)).min();
        // Looked at every ten minutes at least, for the brief.
        tx.wake_at_unix(next.map_or(now + 600, |t| t.min(now + 600)) * 1000);
        changed
    }

    fn poll_notice(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(n) = &mut self.notice else { return false };
        let lasts = match n.undo {
            Undo::Send => self.prefs.wait as f64,
            Undo::Promise => 15.0,
            _ => NOTICE,
        };
        if n.until.is_none() {
            // It goes by itself, so VoiceOver says it while it's there.
            tx.announce(n.text.clone(), rune::LiveRegion::Polite);
        }
        let until = *n.until.get_or_insert(clock + lasts);
        if clock >= until {
            self.notice = None;
            return true;
        }
        tx.wake_at(until);
        false
    }
}

impl Account {
    pub fn can_tell(&self) -> bool {
        self.jobs.is_some()
    }

    /// Gives its thread something to do.
    pub fn tell(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            jobs.send(job).ok();
        }
    }
}

fn notify(a: &Arrived) {
    let what = if a.parsed.subject.is_empty() { "No subject" } else { &a.parsed.subject };
    post_notice(&format!("mail {}", a.entry.id), &a.parsed.name, what, a.entry.thread);
}

/// Shows a sign-in code, which a click copies.
fn tell_code(m: &Mail, code: &str) {
    if !cfg!(test) {
        rune_notify::post(
            &rune_notify::Notification::new(format!("code {}", m.id), format!("{} · {}", crate::codes::spaced(code), m.name))
                .body("Click to copy this code")
                .info("copy", code.to_string())
                .info("message", m.id.to_string()),
        );
    }
}

/// Shows a notification that opens a conversation.
pub fn post_notice(key: &str, title: &str, body: &str, thread: i64) {
    if cfg!(test) {
        return;
    }
    rune_notify::post(&rune_notify::Notification::new(key.to_string(), title).body(body).info("thread", thread.to_string()));
}
