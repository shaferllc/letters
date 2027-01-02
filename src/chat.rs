//! Reaching the people on a meeting in the chat apps someone already has. Letters opens the app at the right person
//! with the words written, and a person sends them. It has no way into the chats themselves.

use rune::{PopupAnchor, PopupItem, PopupMenu, Tx};

use crate::app::{App, now};
use crate::book::{dialed, open_with};
use crate::cal::Busy;
use crate::google::encode;
use crate::provider::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chat {
    Messages,
    Telegram,
    WhatsApp,
    Signal,
    Teams,
    Slack,
    Google,
    Discord,
}

/// Someone to reach, by what's known of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    pub name: String,
    pub address: String,
    /// As something that dials takes it.
    pub phone: String,
}

impl Chat {
    pub const ALL: [Self; 8] = [Self::Messages, Self::Telegram, Self::WhatsApp, Self::Signal, Self::Teams, Self::Slack, Self::Google, Self::Discord];

    pub fn name(self) -> &'static str {
        match self {
            Self::Messages => "Messages",
            Self::Telegram => "Telegram",
            Self::WhatsApp => "WhatsApp",
            Self::Signal => "Signal",
            Self::Teams => "Teams",
            Self::Slack => "Slack",
            Self::Google => "Google Chat",
            Self::Discord => "Discord",
        }
    }

    /// The app that has to be on this Mac. Messages always is, and Google Chat is a page.
    pub fn app(self) -> Option<&'static str> {
        match self {
            Self::Messages | Self::Google => None,
            Self::Telegram => Some("Telegram.app"),
            Self::WhatsApp => Some("WhatsApp.app"),
            Self::Signal => Some("Signal.app"),
            Self::Teams => Some("Microsoft Teams.app"),
            Self::Slack => Some("Slack.app"),
            Self::Discord => Some("Discord.app"),
        }
    }

    /// What opens a chat with someone with some words in it, and whether those words have to be pasted because the
    /// app takes none. None when it can't be said who it's for.
    pub fn link(self, to: &[Who], words: &str) -> Option<(String, bool)> {
        let one = match to { [w] => Some(w), _ => None };
        let phone = one.map(|w| w.phone.as_str()).filter(|p| !p.is_empty());
        // Telegram and WhatsApp want the country too. A number here without one is taken to be in the United States.
        let whole = |p: &str| if p.starts_with('+') { p[1..].to_string() } else if p.len() == 10 { format!("1{p}") } else { p.to_string() };
        let (text, some) = (encode(words), !words.is_empty());
        Some(match self {
            Self::Messages => {
                let all: Vec<&str> = to.iter().map(|w| if w.phone.is_empty() { w.address.as_str() } else { w.phone.as_str() }).filter(|a| !a.is_empty()).collect();
                let all = all.iter().map(|a| encode(a)).collect::<Vec<_>>().join(",");
                if to.len() > 1 { (format!("sms://open?addresses={all}{}", if some { format!("&body={text}") } else { String::new() }), false) } else if to.is_empty() { ("sms:".into(), some) } else if all.is_empty() { return None } else { (format!("sms:{all}{}", if some { format!("&body={text}") } else { String::new() }), false) }
            }
            Self::Telegram => match phone {
                Some(p) => (format!("tg://resolve?phone={}{}", whole(p), if some { format!("&text={text}") } else { String::new() }), false),
                // With no number, Telegram asks who it's for.
                None if some => (format!("tg://msg_url?url={text}"), false),
                None => ("tg://".into(), false),
            },
            Self::WhatsApp => match phone {
                Some(p) => (format!("whatsapp://send?phone={}{}", whole(p), if some { format!("&text={text}") } else { String::new() }), false),
                None if some => (format!("whatsapp://send?text={text}"), false),
                None => ("whatsapp://".into(), false),
            },
            Self::Signal => (phone.map_or_else(|| "sgnl://".to_string(), |p| format!("sgnl://signal.me/#p/+{}", whole(p))), some),
            Self::Teams => {
                let all: Vec<String> = to.iter().filter(|w| !w.address.is_empty()).map(|w| encode(&w.address)).collect();
                if all.is_empty() { ("msteams:".into(), some) } else { (format!("msteams:/l/chat/0/0?users={}{}", all.join(","), if some { format!("&message={text}") } else { String::new() }), false) }
            }
            Self::Slack => ("slack://open".into(), some),
            Self::Google => ("https://chat.google.com/".into(), some),
            Self::Discord => ("discord://".into(), some),
        })
    }
}

/// What's often said around a meeting: an id, its name in the menu, and the words.
pub fn sayings(b: &Busy, link: Option<&str>) -> Vec<(&'static str, &'static str, String)> {
    let title = if b.title.trim().is_empty() { "our meeting".to_string() } else { b.title.trim().to_string() };
    let mut all = vec![
        ("late5", "Running 5 Minutes Late", format!("Running about 5 minutes late for {title}. Sorry!")),
        ("late10", "Running 10 Minutes Late", format!("Running about 10 minutes late for {title}. Sorry!")),
        ("here", "I’m Here", format!("I’m here for {title}.")),
    ];
    if let Some(l) = link {
        all.push(("link", "The Link to Join", format!("Here’s the link for {title}: {l}")));
    }
    all.push(("move", "Could We Move It?", format!("Something came up. Could we move {title} to another time?")));
    all
}

impl App {
    /// The chat apps there are to use.
    pub fn chats(&self) -> Vec<Chat> {
        Chat::ALL.into_iter().filter(|c| match c {
            Chat::Messages => true,
            // It comes with a Google account.
            Chat::Google => self.accounts.iter().any(|a| a.kind == Kind::Google),
            c => self.here.chats[*c as usize],
        }).collect()
    }

    /// Someone by their address, with the number their card has. A mobile one is the likeliest to have chats.
    pub fn reached(&self, name: &str, address: &str) -> Who {
        let card = self.book.of(address);
        let phone = card.and_then(|c| c.phones.iter().filter(|p| dialed(&p.value).is_some()).min_by_key(|p| !matches!(p.label.to_lowercase().as_str(), "mobile" | "iphone"))).and_then(|p| dialed(&p.value));
        let name = card.map(|c| c.name()).or_else(|| Some(name.to_string()).filter(|n| !n.trim().is_empty())).unwrap_or_else(|| address.into());
        Who { name, address: if address.starts_with("card ") { String::new() } else { address.into() }, phone: phone.unwrap_or_default() }
    }

    /// Everyone else on an event who hasn't said no.
    pub fn others_on(&self, b: &Busy) -> Vec<Who> {
        b.people.iter().filter(|p| !p.me && p.said != "no").map(|p| self.reached(&p.name, &p.address)).collect()
    }

    /// Opens a chat with the words in it.
    pub fn chat_with(&mut self, app: Chat, to: &[Who], words: &str, tx: &mut Tx) {
        let Some((link, paste)) = app.link(to, words) else { return self.say("There’s no number or address for them") };
        if paste {
            tx.copy(words);
            let who = match to { [w] => format!(" to {}", w.name), _ => String::new() };
            self.say(&format!("Copied. Paste it in {}{who}", app.name()));
        }
        if app == Chat::Google { tx.open_url(&link).ok(); } else { open_with(&link); }
    }

    /// A menu of the chat apps, each with what there is to say.
    pub fn chat_menu(&mut self, to: Vec<Who>, says: Vec<(&'static str, &'static str, String)>, at: impl Into<PopupAnchor> + Clone + 'static, tx: &mut Tx) {
        let apps = self.chats();
        let menu = apps.iter().enumerate().fold(PopupMenu::new(), |m, (i, c)| if says.is_empty() { m.item(PopupItem::new(format!("{i} open"), c.name())) } else {
            m.submenu(c.name(), says.iter().fold(PopupMenu::new(), |m, (id, name, _)| m.item(PopupItem::new(format!("{i} {id}"), *name))).separator().item(PopupItem::new(format!("{i} open"), "Only Open the Chat")))
        });
        let again = at.clone();
        tx.popup_menu(menu, at, move |s: &mut App, picked, tx| {
            let Some((app, id)) = picked.and_then(|p| p.split_once(' ')).and_then(|(i, id)| Some((*apps.get(i.parse::<usize>().ok()?)?, id))) else { return };
            let words = says.iter().find(|(i, ..)| *i == id).map(|(.., w)| w.clone()).unwrap_or_default();
            s.chat_or_ask(app, to, words, again, tx);
        });
    }

    /// The same for everyone on a meeting.
    pub fn chat_about(&mut self, b: &Busy, at: impl Into<PopupAnchor> + Clone + 'static, tx: &mut Tx) {
        let to = self.others_on(b);
        self.chat_menu(to, sayings(b, crate::agenda::join(&b.words).as_deref()), at, tx);
    }

    /// Messages and Teams can write to several at once. The others are asked who it's for.
    pub fn chat_or_ask(&mut self, app: Chat, to: Vec<Who>, words: String, at: impl Into<PopupAnchor>, tx: &mut Tx) {
        if to.len() < 2 || matches!(app, Chat::Messages | Chat::Teams | Chat::Slack | Chat::Google | Chat::Discord) {
            return self.chat_with(app, &to, &words, tx);
        }
        let menu = to.iter().enumerate().fold(PopupMenu::new(), |m, (i, w)| m.item(PopupItem::new(i.to_string(), if w.phone.is_empty() { format!("{} (no number)", w.name) } else { w.name.clone() }).enabled(!w.phone.is_empty())));
        let menu = menu.separator().item(PopupItem::new("pick", format!("Choose in {}", app.name())));
        tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
            Some("pick") => s.chat_with(app, &[], &words, tx),
            Some(i) => if let Some(w) = i.parse::<usize>().ok().and_then(|i| to.get(i)) { s.chat_with(app, std::slice::from_ref(w), &words, tx) },
            None => {}
        });
    }

    /// The meeting that's on or about to be, for telling people on it something.
    pub fn meeting_now(&self) -> Option<Busy> {
        let at = now();
        self.agenda.coming.iter().filter(|b| !b.whole && b.starts - 30 * 60 <= at && b.ends > at && b.people.iter().any(|p| !p.me)).min_by_key(|b| (b.starts - at).abs()).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_opens_at_the_right_person_with_nothing_slipped_in() {
        let ann = Who { name: "Ann".into(), address: "ann@x.test".into(), phone: "4805550118".into() };
        let of = |c: Chat, to: &[Who], w: &str| c.link(to, w).unwrap();
        assert_eq!(of(Chat::Telegram, std::slice::from_ref(&ann), "5 late & sorry"), ("tg://resolve?phone=14805550118&text=5%20late%20%26%20sorry".into(), false));
        assert_eq!(of(Chat::WhatsApp, &[Who { phone: "+442079460000".into(), ..ann.clone() }], ""), ("whatsapp://send?phone=442079460000".into(), false));
        assert_eq!(of(Chat::Teams, &[ann.clone(), Who { address: "b&c@x.test".into(), ..Who::default() }], "Hi").0, "msteams:/l/chat/0/0?users=ann%40x.test,b%26c%40x.test&message=Hi");
        // Without a number, the app asks. One that takes no words has them copied.
        assert_eq!(of(Chat::Telegram, &[], "Hi").0, "tg://msg_url?url=Hi");
        assert!(of(Chat::Slack, std::slice::from_ref(&ann), "Hi").1 && !of(Chat::Slack, &[ann], "").1);
        assert!(Chat::Messages.link(&[Who::default()], "Hi").is_none());
    }
}
