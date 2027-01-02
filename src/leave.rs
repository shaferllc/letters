//! Leaving lists in the background. What's asked for joins a queue, a few at a time, while the app goes on. A list is asked
//! with the one request mail services agreed on, or by opening its page here and pressing what it says to press, or by
//! email. A page that wants a person is kept in a list for them, and never opens by itself.

use std::collections::VecDeque;

use rune::{El, Tx, col, el, icon, row, text};
use serde::{Deserialize, Serialize};

use crate::app::{App, now, plural};
use crate::google::encode;
use crate::pages::{button, group};
use crate::theme::{Theme, font, icons};
use crate::tls::{self, Jar};

/// How many lists are asked at the same time.
const AT_ONCE: usize = 3;
/// How many pages one list can lead through.
const STEPS: usize = 4;
/// The most of a page that's read.
const BIG: usize = 600 << 10;

/// One list to leave, kept until it's been asked so that quitting doesn't lose it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub account: String,
    pub address: String,
    pub name: String,
    /// The address the list has, which some pages ask for again.
    pub me: String,
    pub web: String,
    pub mail: String,
    pub at_once: bool,
    /// Asked because the sender was blocked, so nothing is said about it.
    pub quiet: bool,
}

/// How it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Went {
    Done,
    /// It takes an email instead.
    Mail,
    /// It wants a person: why, and where.
    Page(String, String),
    /// It couldn't be reached.
    Failed(String),
}

/// A page that's waiting for a person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stuck {
    pub job: Job,
    pub why: String,
    pub page: String,
}

#[derive(Default)]
pub struct Queue {
    pub waiting: VecDeque<Job>,
    pub going: Vec<Job>,
    pub stuck: Vec<Stuck>,
    /// How many went, and how many want a person, since the queue was last empty.
    tally: (usize, usize),
    /// Whether any of what was deleted can be brought back.
    pub moved: bool,
    pub blocked: usize,
}

impl Queue {
    pub fn left(&self) -> usize {
        self.waiting.len() + self.going.len()
    }

    pub fn has(&self, address: &str) -> bool {
        self.waiting.iter().chain(&self.going).any(|j| j.address == address)
    }
}

// Reading a page

const SAYS: [&str; 9] = ["unsubscribe", "opt out", "opt-out", "remove me", "stop receiving", "stop sending", "confirm", "cancel subscription", "leave this list"];
/// Words only a page that's done says.
const DONE: [&str; 20] = ["you have been unsubscribed", "you've been unsubscribed", "you are unsubscribed", "you're unsubscribed", "you are now unsubscribed", "you're now unsubscribed", "successfully unsubscribed", "unsubscribed successfully", "has been unsubscribed", "have unsubscribed", "unsubscribe successful", "successfully opted out", "you have been opted out", "have been removed from", "has been removed from", "successfully removed", "you are not subscribed", "already unsubscribed", "already been unsubscribed", "unsubscription was successful"];
/// Ones that are said before as well, so they count only when there's nothing left to press.
const MAYBE: [&str; 7] = ["no longer receive", "won't receive", "will not receive", "not receive any", "preferences have been", "sorry to see you go", "request has been received"];
const PERSON: [&str; 6] = ["g-recaptcha", "h-captcha", "hcaptcha.com", "cf-turnstile", "recaptcha/api", "captcha"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Field {
    kind: String,
    name: String,
    value: String,
    on: bool,
    /// What's written beside it.
    label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Form {
    action: String,
    post: bool,
    fields: Vec<Field>,
    words: String,
}

/// What a tag says for one of its names.
fn said(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name).map(|i| i + from) {
        from = i + name.len();
        let whole = low[..i].chars().next_back().is_some_and(|c| c.is_ascii_whitespace() || c == '"' || c == '\'');
        let rest = tag[from..].trim_start();
        let next = rest.chars().next();
        if !whole || next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-') {
            continue;
        }
        let Some(v) = rest.strip_prefix('=').map(str::trim_start) else { return Some(String::new()) };
        let v = match v.chars().next() {
            Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or_default(),
            _ => v.split(|c: char| c.is_ascii_whitespace() || c == '>').next().unwrap_or_default(),
        };
        return Some(plain(v));
    }
    None
}

fn plain(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&#x2F;", "/").replace("&#47;", "/").replace("&#61;", "=").replace("&#38;", "&").replace("&amp;", "&")
}

/// The page without its scripts, styles and comments, which can say anything and show nothing.
fn bare(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    while at < html.len() {
        let next = [("<script", "</script"), ("<style", "</style"), ("<template", "</template"), ("<!--", "-->")].iter().filter_map(|(a, b)| low[at..].find(a).map(|i| (i + at, a, b))).min();
        let Some((i, open, shut)) = next else { break };
        out.push_str(&html[at..i]);
        let from = i + open.len();
        at = low[from..].find(shut).map_or(html.len(), |e| (e + from + shut.len()).min(html.len()));
    }
    out.push_str(&html[at.min(html.len())..]);
    out
}

fn words_of(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => { inside = true; out.push(' '); }
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    plain(&out).replace("&nbsp;", " ").replace(['’', '‘'], "'").replace("&rsquo;", "'").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn forms(html: &str) -> Vec<Form> {
    let low = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = low[at..].find("<form").map(|i| i + at) {
        let end = low[i..].find("</form").map_or(html.len(), |e| e + i);
        at = end.max(i + 5);
        let inside = &html[i..end];
        let Some(head) = inside.find('>') else { break };
        let mut f = Form { action: said(&inside[..head], "action").unwrap_or_default(), post: said(&inside[..head], "method").is_some_and(|m| m.eq_ignore_ascii_case("post")), words: words_of(inside), ..Form::default() };
        let mut from = head;
        while let Some(o) = inside[from..].find('<').map(|o| o + from) {
            let Some(e) = inside[o..].find('>').map(|e| e + o) else { break };
            from = e;
            let tag = &inside[o..e];
            let name = tag[1..].split(|c: char| c.is_ascii_whitespace() || c == '/').next().unwrap_or_default().to_ascii_lowercase();
            let mut field = Field { name: said(tag, "name").unwrap_or_default(), value: said(tag, "value").unwrap_or_default(), on: said(tag, "checked").is_some(), ..Field::default() };
            // Words up to the next thing that can be filled in.
            let after = |from: usize| {
                let rest = &inside[from + 1..];
                let low = rest.to_ascii_lowercase();
                let to = ["<input", "<button", "<select", "<textarea", "</form"].iter().filter_map(|t| low.find(t)).min().unwrap_or(rest.len());
                words_of(&rest[..to])
            };
            match name.as_str() {
                "input" => {
                    field.kind = said(tag, "type").unwrap_or_else(|| "text".into()).to_ascii_lowercase();
                    field.label = if matches!(field.kind.as_str(), "checkbox" | "radio") { after(e) } else { field.value.to_lowercase() };
                    if field.value.is_empty() && matches!(field.kind.as_str(), "checkbox" | "radio") { field.value = "on".into() }
                }
                "button" => {
                    field.kind = said(tag, "type").unwrap_or_else(|| "submit".into()).to_ascii_lowercase();
                    let shut = inside[e..].to_ascii_lowercase().find("</button").map_or(inside.len(), |x| x + e);
                    field.label = words_of(&inside[e + 1..shut.max(e + 1)]);
                }
                "select" | "textarea" => field.kind = name,
                _ => continue,
            }
            f.fields.push(field);
        }
        out.push(f);
    }
    out
}

fn asks_to_leave(s: &str) -> bool {
    let s = s.to_lowercase();
    SAYS.iter().any(|w| s.contains(w)) && !["resubscribe", "re-subscribe", "subscribe again", "log in", "sign in"].iter().any(|w| s.contains(w))
}

/// A form filled in to leave everything, or why it can't be.
fn fill(f: &Form, me: &str) -> Result<String, String> {
    if f.fields.iter().any(|x| matches!(x.kind.as_str(), "password" | "file")) {
        return Err("It asks you to sign in".into());
    }
    let ticks: Vec<&Field> = f.fields.iter().filter(|x| matches!(x.kind.as_str(), "checkbox" | "radio")).collect();
    let every = |x: &Field| { let l = &x.label; (asks_to_leave(l) || l.contains("none")) && ["all", "every", "any"].iter().any(|w| l.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w))) };
    let only = |x: &Field| asks_to_leave(&x.label);
    // The one that stops everything, or the only one there is that stops anything.
    let pick = ticks.iter().find(|x| every(x)).or_else(|| ticks.iter().find(|x| only(x)).filter(|_| ticks.iter().filter(|x| only(x)).count() == 1)).copied();
    if !ticks.is_empty() && pick.is_none() {
        return Err("It asks which mail to stop".into());
    }
    if f.fields.iter().any(|x| x.kind == "select") {
        return Err("It asks you to choose something".into());
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for x in f.fields.iter().filter(|x| !x.name.is_empty()) {
        match x.kind.as_str() {
            "hidden" => out.push((x.name.clone(), x.value.clone())),
            "checkbox" | "radio" => if pick.is_some_and(|p| std::ptr::eq(p, x)) { out.push((x.name.clone(), x.value.clone())) },
            "submit" | "button" | "reset" | "image" => {}
            // Nobody has to say why they're leaving.
            "textarea" => out.push((x.name.clone(), String::new())),
            kind => {
                let mail = kind == "email" || x.name.to_lowercase().contains("mail");
                if x.value.is_empty() && !mail {
                    return Err("It asks for something only you know".into());
                }
                out.push((x.name.clone(), if x.value.is_empty() { me.into() } else { x.value.clone() }));
            }
        }
    }
    let press = f.fields.iter().filter(|x| x.kind == "submit").find(|x| asks_to_leave(&x.label)).or_else(|| f.fields.iter().find(|x| x.kind == "submit"));
    if let Some(p) = press.filter(|p| !p.name.is_empty()) {
        out.push((p.name.clone(), p.value.clone()));
    }
    Ok(out.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&"))
}

/// What to do about a page.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Done,
    Send { to: String, post: bool, what: String },
    Person(String),
}

/// Whether two places are the same site, such as www.shop.test and mail.shop.test.
fn same_site(a: &str, b: &str) -> bool {
    let end = |u: &str| tls::parts(u).map(|(h, _)| h.rsplitn(3, '.').take(2).collect::<Vec<_>>().join("."));
    end(a).is_some() && end(a) == end(b)
}

fn read(url: &str, html: &str, me: &str, last: bool) -> Next {
    let page = bare(html);
    let words = words_of(&page);
    if DONE.iter().any(|w| words.contains(w)) {
        return Next::Done;
    }
    let all: Vec<Form> = forms(&page).into_iter().filter(|f| asks_to_leave(&f.words) || f.fields.iter().any(|x| x.kind == "submit" && asks_to_leave(&x.label))).collect();
    if let Some(f) = all.iter().find(|f| f.fields.iter().any(|x| x.kind == "submit" && asks_to_leave(&x.label))).or(all.first()) {
        let low = html.to_ascii_lowercase();
        if PERSON.iter().any(|p| low.contains(p)) {
            return Next::Person("It checks that you’re a person".into());
        }
        let to = if f.action.trim().is_empty() || f.action.trim() == "#" { Some(url.to_string()) } else { tls::join(url, &f.action) };
        let Some(to) = to.filter(|t| same_site(url, t)) else { return Next::Person("It sends what you press to another site".into()) };
        return match fill(f, me) {
            Ok(what) => Next::Send { to, post: f.post, what },
            Err(why) => Next::Person(why),
        };
    }
    if MAYBE.iter().any(|w| words.contains(w)) {
        return Next::Done;
    }
    // A link to press, on a page with no form.
    if !last && let Some(to) = crate::quit::link_in(&page).filter(|t| t != url && same_site(url, t)) {
        return Next::Send { to, post: false, what: String::new() };
    }
    Next::Person(if words.len() < 40 { "Its page needs a browser".into() } else { "It didn’t say whether it worked".into() })
}

/// Goes to a list's page and leaves, as a person would, with nothing kept between lists.
fn visit(web: &str, me: &str) -> Went {
    let mut jar = Jar::default();
    let mut ask = tls::page(web, None, BIG, &mut jar);
    for step in 0..STEPS {
        let (url, html) = match ask {
            Ok(x) => x,
            Err(e) if step == 0 => return Went::Failed(e.to_string()),
            Err(e) => return Went::Page(format!("It stopped partway: {e}"), web.into()),
        };
        match read(&url, &html, me, step + 1 == STEPS) {
            Next::Done => return Went::Done,
            Next::Person(why) => return Went::Page(why, web.into()),
            Next::Send { to, post: true, what } => ask = tls::page(&to, Some(&what), BIG, &mut jar),
            Next::Send { to, what, .. } => {
                let to = if what.is_empty() { to } else { format!("{}?{what}", to.split('?').next().unwrap_or(&to)) };
                ask = tls::page(&to, None, BIG, &mut jar);
            }
        }
    }
    Went::Page("It kept asking for more".into(), web.into())
}

/// Leaves one list, by the surest way that works.
fn leave(j: &Job) -> Went {
    if j.web.is_empty() {
        return if j.mail.is_empty() { Went::Failed("It gives no way to ask".into()) } else { Went::Mail };
    }
    if j.at_once && tls::unsubscribe(&j.web).is_ok() {
        return Went::Done;
    }
    match visit(&j.web, &j.me) {
        Went::Done => Went::Done,
        // An email does as well, and asks nothing of anyone.
        _ if !j.mail.is_empty() => Went::Mail,
        Went::Failed(why) => Went::Page(why, j.web.clone()),
        other => other,
    }
}

impl App {
    /// Reads what was still to go when Letters was last open.
    pub fn read_leaving(&mut self) {
        let of = |k: &str| self.store.setting(k).unwrap_or_default();
        self.leave.waiting = serde_json::from_str(&of("leave queue")).unwrap_or_default();
        self.leave.stuck = serde_json::from_str(&of("leave stuck")).unwrap_or_default();
        self.next_to_leave();
    }

    fn keep_leaving(&self) {
        let all: Vec<&Job> = self.leave.going.iter().chain(&self.leave.waiting).collect();
        self.store.set_setting("leave queue", &if all.is_empty() { String::new() } else { serde_json::to_string(&all).unwrap_or_default() }).ok();
        self.store.set_setting("leave stuck", &if self.leave.stuck.is_empty() { String::new() } else { serde_json::to_string(&self.leave.stuck).unwrap_or_default() }).ok();
    }

    /// Adds lists to the queue. One that's in it already isn't asked twice.
    pub fn leave_these(&mut self, all: Vec<Job>) {
        for j in all {
            if let Some(had) = self.leave.waiting.iter_mut().chain(&mut self.leave.going).find(|x| x.address == j.address) {
                had.quiet &= j.quiet;
            } else {
                self.leave.stuck.retain(|s| s.job.address != j.address);
                self.store.set_left(&j.address, now()).ok();
                self.leave.waiting.push_back(j);
            }
        }
        self.keep_leaving();
        self.next_to_leave();
    }

    /// Asks the lists of someone who's being blocked to stop, where that's safe: one that's who it says it is, and not a scam,
    /// which would learn that someone is there.
    pub fn ask_to_stop(&mut self, who: &str) {
        if !self.prefs.block_leaves {
            return;
        }
        let place = who.strip_prefix('@');
        let mut newest: std::collections::HashMap<&str, &crate::store::Mail> = std::collections::HashMap::new();
        for m in self.mail.iter().chain(&self.junk).chain(&self.results).filter(|m| m.address == who || place.is_some_and(|p| crate::provider::domain(&m.address) == p)) {
            let e = newest.entry(m.address.as_str()).or_insert(m);
            if m.received > e.received { *e = m }
        }
        let mut all: Vec<crate::store::Mail> = newest.into_values().cloned().collect();
        if all.is_empty() && place.is_none() {
            all = self.store.ids_from(who).unwrap_or_default().into_iter().max().and_then(|id| self.store.get(id).ok().flatten()).into_iter().collect();
        }
        let jobs: Vec<Job> = all.into_iter().take(12).filter_map(|m| {
            self.way_out(&m).filter(|w| *w != crate::quit::Way::Block)?;
            let l = self.leave_of(m.id, m.bulk)?;
            let me = self.store.extra(m.id).to.into_iter().find(|a| self.is_mine(&m.account, a)).unwrap_or_else(|| m.account.clone());
            Some(Job { account: m.account, address: m.address, name: m.name, me, web: l.web, mail: l.mail, at_once: l.at_once, quiet: true })
        }).collect();
        if !jobs.is_empty() {
            self.leave_these(jobs);
        }
    }

    fn next_to_leave(&mut self) {
        // Without a window, as in a test, they wait.
        let Some(handle) = self.handle.clone() else { return };
        while self.leave.going.len() < AT_ONCE {
            let Some(j) = self.leave.waiting.pop_front() else { return };
            self.leave.going.push(j.clone());
            let handle = handle.clone();
            std::thread::spawn(move || {
                let step = crate::wire::begin(&j.account, &format!("Unsubscribing from {}", j.address), &tls::parts(&j.web).map_or_else(|| "By email".to_string(), |(h, _)| h));
                let went = leave(&j);
                step.end(matches!(went, Went::Done | Went::Mail), &match &went { Went::Done => "Done".to_string(), Went::Mail => "It takes an email".into(), Went::Page(why, _) | Went::Failed(why) => why.clone() });
                handle.update(move |s: &mut App, tx| s.left_one(&j.address, went, tx));
            });
        }
    }

    /// Once a list has answered.
    pub fn left_one(&mut self, address: &str, went: Went, tx: &mut Tx) {
        let j = match self.leave.going.iter().position(|j| j.address == address) {
            Some(i) => self.leave.going.remove(i),
            None => match self.leave.waiting.iter().position(|j| j.address == address) { Some(i) => self.leave.waiting.remove(i).unwrap_or_default(), None => return },
        };
        match went {
            Went::Mail if j.quiet => self.unsubscribe_by_mail(&j.account, &j.mail),
            _ if j.quiet => {}
            Went::Done => self.leave.tally.0 += 1,
            Went::Mail => {
                self.unsubscribe_by_mail(&j.account, &j.mail);
                self.leave.tally.0 += 1;
            }
            // What's blocked stays out whether it was asked or not, so there's nothing for anyone to do.
            _ if self.is_blocked(&j.address) => self.leave.tally.0 += 1,
            Went::Page(why, page) => {
                self.store.drop_left(&j.address).ok();
                self.leave.tally.1 += 1;
                self.leave.stuck.push(Stuck { job: j, why, page });
            }
            Went::Failed(why) => {
                self.store.drop_left(&j.address).ok();
                self.leave.tally.1 += 1;
                let page = j.web.clone();
                self.leave.stuck.push(Stuck { job: j, why, page });
            }
        }
        self.keep_leaving();
        if self.leave.left() == 0 {
            self.say_left();
        }
        self.next_to_leave();
        self.read_quit();
        tx.animated();
    }

    /// Says how it all went, once the last has answered.
    fn say_left(&mut self) {
        let (left, stuck) = std::mem::take(&mut self.leave.tally);
        if (left, stuck) == (0, 0) {
            return;
        }
        let blocked = std::mem::take(&mut self.leave.blocked);
        let mut told = Vec::new();
        if left > 0 {
            told.push(format!("Unsubscribed from {} and deleted what they sent", plural(left, "sender")));
        }
        if blocked > 0 {
            told.push(format!("{} {}", if told.is_empty() { "Blocked" } else { "blocked" }, plural(blocked, "sender")));
        }
        let mut out = told.join(", ");
        if stuck > 0 {
            if !out.is_empty() {
                out += ". ";
            }
            out += &format!("{} you, under Go, Unsubscribe From Several Senders", if stuck == 1 { "One needs".to_string() } else { format!("{stuck} need") });
        }
        let undo = if std::mem::take(&mut self.leave.moved) { crate::app::Undo::Archive } else { crate::app::Undo::Nothing };
        self.say_with(&out, undo);
    }

    /// Opens the page of a list that wants a person. Only when it's pressed.
    fn open_stuck(&mut self, i: usize, tx: &mut Tx) {
        let Some(s) = self.leave.stuck.get(i).cloned() else { return };
        // Only a page of the web, whatever it says it is.
        if tls::parts(&s.page).is_some() {
            tx.open_url(&s.page).ok();
        }
        self.stuck_done(i);
        self.store.set_left(&s.job.address, now()).ok();
    }

    fn stuck_done(&mut self, i: usize) {
        if i < self.leave.stuck.len() {
            self.leave.stuck.remove(i);
            self.keep_leaving();
        }
    }

    fn block_stuck(&mut self, i: usize, tx: &mut Tx) {
        if let Some(s) = self.leave.stuck.get(i).cloned() {
            self.stuck_done(i);
            self.block_now(&[s.job.address], false, tx);
        }
    }
}

/// Over the list while lists are being left. Nothing waits for it.
pub fn strip(app: &App, t: &Theme) -> Option<El> {
    let n = app.leave.left();
    (n > 0).then(|| row().key("leaving").role("status").w_full().px(16.0).py(7.0).gap(9.0).items_center()
        .child(el().size(7.0, 7.0).radius(3.5).fill(t.accent))
        .child(text(format!("Unsubscribing in the background, {n} to go")).font(font(12.5, 500.0)).color(t.soft).truncate().grow(1.0).min_w(0.0)))
}

/// The lists that want a person, with why.
pub fn stuck(app: &App, t: &Theme, hair: f32) -> Option<El> {
    if app.leave.stuck.is_empty() {
        return None;
    }
    let lines = app.leave.stuck.iter().enumerate().map(|(i, s)| {
        row().key(format!("stuck-{}", s.job.address)).w_full().px(14.0).py(9.0).gap(12.0).items_center()
            .child(crate::ui::avatar(app, &s.job.address, &s.job.name, true, 30.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(s.job.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(s.why.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
            .child(button(t, &format!("stuck-block-{i}"), "Block Instead", false).h(28.0).on_press(move |s: &mut App, tx: &mut Tx| s.block_stuck(i, tx)))
            .child(button(t, &format!("stuck-open-{i}"), "Open Page", true).h(28.0).on_press(move |s: &mut App, tx: &mut Tx| s.open_stuck(i, tx)))
            .child(el().key(format!("stuck-gone-{i}")).role("button").label(format!("Leave {} off this list", s.job.name)).help("Take it off this list").focusable(true).size(26.0, 26.0).center().radius(7.0).hover(t.hover).child(icon(&icons::CLOSE, 11.0).color(t.soft)).on_press(move |s: &mut App| s.stuck_done(i)))
    }).collect();
    Some(col().w_full().gap(8.0).child(crate::pages::title(t, &icons::PERSON, "These need you")).child(group(t, hair, lines)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "https://mail.shop.test/u?id=7";

    fn send(n: Next) -> (String, bool, String) {
        match n { Next::Send { to, post, what } => (to, post, what), other => panic!("{other:?}") }
    }

    #[test]
    fn a_page_that_says_its_done_is_done() {
        assert_eq!(read(AT, "<h1>You&#39;ve been unsubscribed.</h1><form action=/again><button>Resubscribe</button></form>", "me@x.test", false), Next::Done);
        assert_eq!(read(AT, "<p>You will no longer receive our mail.</p>", "me@x.test", false), Next::Done);
        // What's only in a script, or said before it's been pressed, isn't an answer.
        let page = "<script>var ok = 'You have been unsubscribed'</script><p>Press to no longer receive mail</p><form method=post action='/go'><input type=hidden name=t value='a&amp;b'><input type=submit name=do value='Unsubscribe'></form>";
        assert_eq!(send(read(AT, page, "me@x.test", false)), ("https://mail.shop.test/go".into(), true, "t=a%26b&do=Unsubscribe".into()));
    }

    #[test]
    fn forms_are_filled_in_to_leave_everything_or_not_at_all() {
        let one = |inside: &str| read(AT, &format!("<form method=POST action='https://www.shop.test/x'>{inside}<button>Confirm</button></form> unsubscribe"), "me+1@x.test", false);
        assert_eq!(send(one("<input type=email name=email>")).2, "email=me%2B1%40x.test");
        let topics = "<label><input type=checkbox name=news checked> News</label><label><input type=checkbox name=all value=1> Unsubscribe from all email</label>";
        assert_eq!(send(one(topics)).2, "all=1", "what's ticked to keep coming isn't sent");
        assert!(matches!(one("<input type=checkbox name=news checked> News <input type=checkbox name=sale> Sales"), Next::Person(_)));
        assert!(matches!(one("<input type=password name=p>"), Next::Person(_)));
        assert!(matches!(one("<input name=phone>"), Next::Person(_)));
        assert!(matches!(one("<div class=g-recaptcha></div>"), Next::Person(_)));
        // Nothing goes to another site, or in the clear to a strange one.
        assert!(matches!(read(AT, "<form method=post action='https://evil.test/x'><button>Unsubscribe</button></form>", "m@x.test", false), Next::Person(_)));
        // A page that asks for a sign-in has nothing to press here.
        assert!(matches!(read(AT, "<form action=/login><input name=user><input type=password name=p><button>Log in</button></form>", "m@x.test", false), Next::Person(_)));
    }

    #[test]
    fn a_link_is_followed_once_on_the_same_site() {
        assert_eq!(send(read(AT, "<p>Sure?</p><a href='https://mail.shop.test/yes?id=7'>Yes, unsubscribe me</a>", "m@x.test", false)), ("https://mail.shop.test/yes?id=7".into(), false, String::new()));
        assert!(matches!(read(AT, "<a href='https://other.test/yes'>Unsubscribe</a> and a good many more words than forty letters", "m@x.test", false), Next::Person(_)));
        assert!(matches!(read(AT, "<div id=app></div>", "m@x.test", false), Next::Person(w) if w.contains("browser")));
        for odd in ["<form", "<form action=", "<form><input", "<!--", "<script", "<form><button>é", "<form method=post><input name='"] {
            read(AT, odd, "m@x.test", false);
        }
    }
}
