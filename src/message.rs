//! Reads messages into what Letters shows. HTML becomes plain text, so nothing in a message can
//! run, load a picture or tell its sender it was opened.

use mail_parser::MessageParser;
use serde::{Deserialize, Serialize};

use crate::event::{self, Event};
use crate::provider;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub name: String,
    pub address: String,
    pub to: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<String>,
    /// Whether a machine sent it: a mailing list, an alert or a receipt.
    pub bulk: bool,
    /// The Message-ID its conversation began with, as far as it says.
    pub root: String,
    /// The Message-ID it answers.
    pub answers: String,
    pub extra: Extra,
    /// Its HTML with the pictures it carries put in place, when it has any worth showing.
    pub html: String,
}

/// What a message says that only matters once it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    /// Where answers should go, when it's not who sent it.
    pub reply_to: String,
    pub message_id: String,
    pub references: Vec<String>,
    pub leave: Option<Leave>,
    pub event: Option<Event>,
    /// The sites its links go to.
    pub sites: Vec<String>,
    /// What the mail service found out about who sent it: checks that failed, such as `dmarc`.
    pub failed: Vec<String>,
    /// Whether the mail service itself called it spam, or a bulk service's marks are missing.
    pub flagged: bool,
}

/// The ways a mailing list gives to stop its mail.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leave {
    pub web: String,
    pub mail: String,
    /// Whether one request to `web` is enough, with no page to fill in.
    pub at_once: bool,
}

pub fn read(raw: &[u8]) -> Option<Parsed> {
    let m = MessageParser::default().parse(raw)?;
    let from = m.from().and_then(|a| a.first());
    let address = from.and_then(|f| f.address()).unwrap_or_default().trim().to_lowercase();
    let name = from.and_then(|f| f.name()).map(tidy).filter(|n| !n.is_empty());
    let to = m.to().and_then(|a| a.first());
    let html = m.body_html(0);
    let text = m.body_text(0);
    // The parser makes either from the other, so a message with real HTML is told by its parts.
    let body = match (text, html) {
        (_, Some(h)) if looks_html(&h) && !has_plain(&m) => from_html(&h),
        // Some senders make the text part badly, with the page's styles left in it.
        (Some(t), Some(h)) if looks_html(&h) && has_styles(&t) => from_html(&h),
        (Some(t), _) => plain(&t),
        (None, Some(h)) => from_html(&h),
        _ => String::new(),
    };
    Some(Parsed {
        name: name.unwrap_or_else(|| address.clone()),
        to: to.and_then(|t| t.address()).unwrap_or_default().to_lowercase(),
        subject: m.subject().map(tidy).unwrap_or_default(),
        body,
        attachments: m.attachments().filter_map(|a| a.attachment_name().map(tidy)).collect(),
        bulk: m.list_unsubscribe().is_some() || automatic(&m, &address),
        answers: m.in_reply_to().and_then(|l| l.first().map(|id| id.to_string())).unwrap_or_default(),
        extra: extra(&m),
        html: page(&m),
        root: (m.references().and_then(|l| l.first().map(|id| id.to_string())))
            .or_else(|| m.in_reply_to().and_then(|l| l.first().map(|id| id.to_string())))
            .or_else(|| m.message_id().map(Into::into))
            .unwrap_or_default(),
        address,
    })
}

fn has_styles(text: &str) -> bool {
    let rule = |s: &str| s.split_once('}').is_some_and(|(r, _)| r.contains(':') && r.contains(';'));
    text.split('{').skip(1).filter(|s| rule(s)).count() > 1
}

fn extra(m: &mail_parser::Message<'_>) -> Extra {
    let all = |a: Option<mail_parser::AddressList<'_>>| -> Vec<String> {
        a.into_iter().flat_map(|a| a.mailboxes()).filter_map(|a| a.address()).map(str::to_lowercase).collect()
    };
    let mut ids: Vec<String> = m.references().map(|l| l.iter().map(|id| id.to_string()).collect()).unwrap_or_default();
    if ids.is_empty() {
        ids = m.in_reply_to().map(|l| l.iter().map(|id| id.to_string()).collect()).unwrap_or_default();
    }
    // A calendar part is the invitation. Google attaches the same thing again as a file.
    let calendar = m.parts().find(|p| p.is_content_type("text", "calendar") || p.is_content_type("application", "ics"));
    Extra {
        to: all(m.to()),
        cc: all(m.cc()),
        reply_to: all(m.reply_to()).into_iter().next().unwrap_or_default(),
        message_id: m.message_id().unwrap_or_default().into(),
        references: ids,
        leave: leave(
            &header(m, "List-Unsubscribe").unwrap_or_default(),
            &header(m, "List-Unsubscribe-Post").unwrap_or_default(),
        ),
        sites: sites(m),
        failed: failed(m),
        flagged: header(m, "X-Spam-Flag").is_some_and(|v| v.eq_ignore_ascii_case("yes")),
        event: calendar.and_then(|p| event::read(&p.text().map_or_else(|| String::from_utf8_lossy(&p.decoded()).into_owned(), |t| t.into_owned()))),
    }
}

/// The message's HTML, with pictures that came inside it written into it.
fn page(m: &mail_parser::Message<'_>) -> String {
    const MOST: usize = 3 << 20;
    let Some(part) = m.html_body().next().filter(|p| p.is_content_type("text", "html")) else {
        // Some senders put HTML where the plain text should be.
        let text = m.body_text(0).unwrap_or_default();
        let start: String = text.trim_start().chars().take(9).collect::<String>().to_lowercase();
        return if start.starts_with("<!doctype") || start.starts_with("<html") { text.into_owned() } else { String::new() };
    };
    let mut html = part.text().map(|t| t.into_owned()).unwrap_or_default();
    for p in m.parts() {
        let (Some(id), Some(kind)) = (p.content_id(), p.content_type()) else { continue };
        let kind = format!("{kind:?}").to_lowercase();
        let Some(kind) = ["png", "jpeg", "gif", "webp"].into_iter().find(|k| kind.contains(k)) else { continue };
        let from = format!("cid:{}", id.trim_matches(['<', '>']));
        if html.contains(&from) && html.len() < MOST {
            html = html.replace(&from, &format!("data:image/{kind};base64,{}", crate::smtp::base64(&p.decoded())));
        }
    }
    html
}

/// The sites a message's links go to, once each.
fn sites(m: &mail_parser::Message<'_>) -> Vec<String> {
    let text = m.body_html(0).or_else(|| m.body_text(0)).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for rest in text.split("://").skip(1) {
        let host: String = rest.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '-')).collect();
        let host = host.to_lowercase();
        if host.contains('.') && !out.contains(&host) && out.len() < 40 {
            out.push(host);
        }
    }
    out
}

/// The checks on the sender that the receiving service says failed. Only its own word counts,
/// which is the first such header, since a sender can write others below it.
fn failed(m: &mail_parser::Message<'_>) -> Vec<String> {
    let said = header(m, "Authentication-Results").unwrap_or_default().to_lowercase();
    ["dmarc", "spf", "dkim"].into_iter().filter(|c| said.contains(&format!("{c}=fail"))).map(Into::into).collect()
}

/// A header line's value as it came, with its folds undone.
fn header(m: &mail_parser::Message<'_>, name: &str) -> Option<String> {
    let all = String::from_utf8_lossy(m.root_part().raw_headers()).replace("\r\n", "\n");
    let mut lines = all.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some((_, v)) = line.split_once(':').filter(|(n, _)| n.trim_end().eq_ignore_ascii_case(name)) {
            let mut out = v.trim().to_string();
            while let Some(more) = lines.next_if(|l| l.starts_with([' ', '\t'])) {
                out.push(' ');
                out += more.trim();
            }
            return Some(out);
        }
    }
    None
}

fn leave(ways: &str, post: &str) -> Option<Leave> {
    let ways: String = ways.split_whitespace().collect();
    let mut out = Leave { at_once: post.to_lowercase().contains("one-click"), ..Leave::default() };
    for way in ways.split('<').filter_map(|w| w.split_once('>')).map(|(w, _)| w) {
        let low = way.to_lowercase();
        if low.starts_with("https://") && out.web.is_empty() {
            out.web = way.into();
        } else if low.starts_with("mailto:") && out.mail.is_empty() {
            out.mail = way[7..].into();
        }
    }
    (!out.web.is_empty() || !out.mail.is_empty()).then_some(out)
}

/// Whether a program wrote it, going by its headers and by who it says it's from.
fn automatic(m: &mail_parser::Message<'_>, address: &str) -> bool {
    let says = |h: &str, any: &[&str]| {
        header(m, h).is_some_and(|v| any.iter().any(|w| v.trim().to_lowercase().starts_with(w)))
    };
    let name = address.split('@').next().unwrap_or_default().replace(['-', '_', '.'], "");
    // Google Calendar marks people's invitations as automatic, but someone sent them.
    let invited = m.parts().any(|p| p.is_content_type("text", "calendar"));
    // Help desks send through the same services, but by then someone is talking to someone.
    let answers = m.in_reply_to().is_some() || m.references().is_some();
    !invited
        && (says("Auto-Submitted", &["auto-generated", "auto-notified"])
            || says("Precedence", &["bulk", "list", "junk"])
            || (sent_in_bulk(m) && !answers)
            || ["service", "services", "smtp", "billing", "receipt", "receipts", "orders", "digest", "updates"].contains(&name.as_str())
            || ["noreply", "donotreply", "mailerdaemon", "notification", "alert", "wordpress", "crondaemon", "newsletter"]
                .iter()
                .any(|w| name.contains(w)))
}

/// Whether it carries the marks of the services that send mail for websites and shops.
fn sent_in_bulk(m: &mail_parser::Message<'_>) -> bool {
    const MARKS: [&str; 18] = [
        "Feedback-ID", "X-SES-Outgoing", "X-SG-EID", "X-Mailgun-Sid", "X-Mailgun-Sending-Ip", "X-Mandrill-User",
        "X-PM-Message-Id", "X-MC-User", "X-MJ-Mid", "X-SFMC-Stack", "X-CSA-Complaints", "X-PHP-Originating-Script",
        "X-Cron-Env", "X-Campaign", "X-EmailType-Id", "X-Report-Abuse", "X-Entity-Ref-ID", "X-Msg-EID",
    ];
    let all = String::from_utf8_lossy(m.root_part().raw_headers()).to_lowercase();
    let names: Vec<&str> = all.lines().filter_map(|l| l.split_once(':')).map(|(n, _)| n.trim_end()).collect();
    MARKS.iter().any(|w| names.contains(&w.to_lowercase().as_str()))
        || header(m, "X-Mailer").is_some_and(|x| x.to_lowercase().contains("phpmailer"))
}

/// What names a message on a server that has no ids of its own, from its header: its Message-ID,
/// or a number made from who sent it and when for the few that have none.
pub fn key(header: &[u8]) -> String {
    let id = MessageParser::default().parse(header).and_then(|m| m.message_id().map(ToString::to_string));
    let id: String = id.unwrap_or_default().chars().filter(|c| !c.is_control()).take(900).collect();
    if id.trim().is_empty() {
        format!("~{:x}", provider::id("", String::from_utf8_lossy(header).trim()))
    } else {
        id
    }
}

/// Whether a server can be asked for this key.
pub fn searchable(key: &str) -> bool {
    !key.starts_with('~') && key.is_ascii()
}

/// Plain text, for senders who don't quite send that. Some put their HTML where it should be, and
/// some leave the lines that describe a part at the top of it.
fn plain(s: &str) -> String {
    let mut rest = s.trim_start();
    while let Some((line, more)) = rest.split_once('\n') {
        if !line.get(..8).is_some_and(|h| h.eq_ignore_ascii_case("content-")) || !line.contains(':') {
            break;
        }
        rest = more.trim_start_matches(['\r', '\n']);
    }
    let start: String = rest.trim_start().chars().take(12).collect::<String>().to_lowercase();
    let tags = ["<!doctype", "<html", "<!--", "<head", "<body", "<table", "<div", "<style", "<p>", "<p "];
    if tags.iter().any(|t| start.starts_with(t)) { from_html(rest) } else { uncoded(&clean(rest)) }
}

/// Whether the message has a plain version worth reading, not just a stub pointing at the web.
fn has_plain(m: &mail_parser::Message<'_>) -> bool {
    let plain = m.text_body().next().is_some_and(|p| p.is_content_type("text", "plain"));
    plain && m.body_text(0).is_some_and(|t| t.trim().len() > 200)
}

fn looks_html(s: &str) -> bool {
    s.contains("</") || s.contains("/>") || s.contains("<br")
}

/// One line, with runs of space closed up and invisible padding gone.
pub fn tidy(s: &str) -> String {
    let s: String = s.chars().filter(|c| !hidden(*c)).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Characters newsletters pad previews with, and ones that reorder text to disguise it.
fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        || (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
}

/// Plain text without a page's codes for spaces and quotes, which careless senders leave in. One or
/// two might be what someone meant to write, so it takes more than that, or ones no one types.
pub fn uncoded(s: &str) -> String {
    const NEVER_TYPED: [&str; 6] = ["&zwnj;", "&#847;", "&#8199;", "&#8203;", "&#173;", "&shy;"];
    const CODES: [&str; 8] = ["&nbsp;", "&rsquo;", "&lsquo;", "&ldquo;", "&rdquo;", "&#39;", "&mdash;", "&amp;"];
    let has = NEVER_TYPED.iter().any(|c| s.contains(c)) || CODES.iter().map(|c| s.matches(c).count()).sum::<usize>() > 2;
    if has { clean(&unescape(s)) } else { s.to_string() }
}

/// Text with at most one blank line in a row.
fn clean(s: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in s.lines() {
        let line: String = line.chars().filter(|c| !hidden(*c)).collect();
        let line = line.trim_end().replace(['\t', '\u{a0}'], " ");
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(&line);
    }
    out
}

/// The first words of a body, for the list.
pub fn snippet(body: &str) -> String {
    let start: String = body.chars().take(600).collect();
    let words = start.split_whitespace().filter(|w| !w.starts_with("http") && !w.starts_with("(http"));
    let s = words.collect::<Vec<_>>().join(" ");
    s.chars().take(160).collect()
}

/// The words in some HTML, laid out in lines and paragraphs.
pub fn from_html(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    // Inside an element whose contents aren't words.
    let mut skip: Option<String> = None;
    // Whether the last thing was a line break, so that two make a blank line.
    let mut broke = false;
    while let Some(i) = rest.find('<') {
        let (words, tag_on) = rest.split_at(i);
        if skip.is_none() {
            push_words(&mut out, words);
            broke &= words.trim().is_empty();
        }
        if let Some(comment) = tag_on.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |e| &comment[e + 3..]);
            continue;
        }
        let Some(end) = tag_end(tag_on) else {
            rest = "";
            break;
        };
        let tag = &tag_on[1..end];
        rest = &tag_on[end + 1..];
        let closing = tag.starts_with('/');
        let name: String = (tag.trim_start_matches('/').chars())
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if name.is_empty() && !tag.starts_with(['!', '/', '?']) {
            // A bare "<" in the text, as in "a < b".
            if skip.is_none() {
                push_words(&mut out, "<");
            }
            rest = &tag_on[1..];
            continue;
        }
        if let Some(s) = &skip {
            if closing && *s == name {
                skip = None;
            }
            continue;
        }
        match name.as_str() {
            "script" | "style" | "head" | "title" | "template" | "svg" if !closing => {
                if !tag.ends_with('/') {
                    skip = Some(name);
                }
            }
            "br" => {
                line(&mut out);
                if !out.is_empty() && !out.ends_with("\n\n") && broke {
                    out.push('\n');
                }
                broke = true;
                continue;
            }
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "table" | "ul" | "ol"
            | "hr" | "section" | "article" => paragraph(&mut out),
            "li" if !closing => {
                line(&mut out);
                out.push_str("•\u{a0}");
            }
            "div" | "tr" | "li" | "pre" | "header" | "footer" | "center" => line(&mut out),
            "td" | "th" if closing => {
                if !out.is_empty() && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
            }
            _ => {}
        }
        broke = false;
    }
    if skip.is_none() {
        push_words(&mut out, rest);
    }
    let lines: Vec<&str> = (out.lines().map(str::trim))
        .filter(|l| *l != "•")
        .collect();
    clean(&lines.join("\n").replace("•\u{a0}", "• "))
}

/// Where a tag closes, minding `>` inside quoted attributes.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    let mut value = false;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            // A stray apostrophe outside a value opens nothing.
            (None, '"' | '\'') if value => quote = Some(c),
            (None, '>') => return Some(i),
            _ => {}
        }
        value = c == '=' || (value && c.is_whitespace());
    }
    // An unclosed quote: take the first end there is.
    s.find('>')
}

fn line(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn paragraph(out: &mut String) {
    line(out);
    if !out.is_empty() && !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn push_words(out: &mut String, s: &str) {
    let s = unescape(s);
    let mut gap = s.starts_with(char::is_whitespace);
    for word in s.split_whitespace() {
        if gap && !out.is_empty() && !out.ends_with([' ', '\n', '\u{a0}']) {
            out.push(' ');
        }
        out.push_str(word);
        gap = true;
    }
    if s.ends_with(char::is_whitespace) && !out.is_empty() && !out.ends_with([' ', '\n', '\u{a0}']) {
        out.push(' ');
    }
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(e, _)| e);
        let Some((e, c)) = end.and_then(|e| Some((e, entity(&rest[1..e])?))) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        out.push(c);
        rest = &rest[e + 1..];
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let n = match n.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(n);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "shy" => '\u{ad}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "bull" => '•',
        "middot" => '·',
        "rarr" => '→',
        "larr" => '←',
        "eacute" => 'é',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "auml" => 'ä',
        "ntilde" => 'ñ',
        "egrave" => 'è',
        "aacute" => 'á',
        "oacute" => 'ó',
        "iacute" => 'í',
        "ccedil" => 'ç',
        "lsaquo" => '‹',
        "rsaquo" => '›',
        "laquo" => '«',
        "raquo" => '»',
        "euro" => '€',
        "pound" => '£',
        "times" => '×',
        "deg" => '°',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_reads_as_paragraphs_without_its_scripts_styles_or_trackers() {
        let html = r#"<html><head><title>no</title><style>p{color:red}</style></head><body>
            <!-- hidden > --><div>Hello&nbsp;<b>Tom</b>,</div><p>Your order   shipped &amp; is <a href="https://x.test/?a=1>2">on its way</a>.</p>
            <ul><li>One</li><li>Two</li></ul><script>alert('<p>')</script>
            <img src="https://t.test/open.gif" alt="x">3 < 4<br>Bye&#8217;s &unknown; it's</body></html>"#;
        assert_eq!(
            from_html(html),
            "Hello Tom,\n\nYour order shipped & is on its way.\n\n• One\n• Two\n\n3 < 4\nBye’s &unknown; it's"
        );
    }

    #[test]
    fn two_line_breaks_leave_a_blank_line() {
        assert_eq!(from_html("a<br><br/>b<br>c<br> <br>d"), "a\n\nb\nc\n\nd");
        assert_eq!(from_html("<div>a</div><div>b</div>"), "a\nb");
    }

    #[test]
    fn broken_html_never_panics() {
        for s in ["<", "<p", "&", "&#xffffffff;", "<a href='", "<style>x", "é<é>é&é;", "</", "<!--", "<b '>x"] {
            from_html(s);
        }
    }

    #[test]
    fn a_message_reads_with_its_encodings_undone() {
        let raw = "From: =?utf-8?q?Caf=C3=A9_Zo=C3=AB?= <News@Zoe.test>\r\nTo: tom@example.test\r\n\
            Subject: =?utf-8?b?SGVsbG8g4piV?=\r\nList-Unsubscribe: <https://zoe.test/u>\r\n\
            Content-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
            <p>Fresh=20beans =E2=80=94 today</p><p>&zwnj;&nbsp;&zwnj;</p>";
        let m = read(raw.as_bytes()).unwrap();
        assert_eq!((m.name.as_str(), m.address.as_str()), ("Café Zoë", "news@zoe.test"));
        assert_eq!(m.subject, "Hello ☕");
        assert_eq!(m.body, "Fresh beans — today");
        assert!(m.bulk);
    }

    #[test]
    fn snippets_skip_links_and_padding() {
        assert_eq!(snippet("Hi\n\nhttps://a.test/x see  this"), "Hi see this");
        assert_eq!(tidy("a\u{200c}\u{34f} \n b"), "a b");
    }

    #[test]
    fn ways_to_unsubscribe_and_machines_are_told_apart() {
        let m = read(b"From: Deals <hi@b.test>\r\nReply-To: help@b.test\r\nCc: X <x@c.test>, y@c.test\r\nMessage-ID: <1@b>\r\nReferences: <a@b> <c@b>\r\nList-Unsubscribe: <mailto:off@b.test?subject=stop>,\r\n <https://b.test/u?i=1>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n\r\nHi").unwrap();
        assert_eq!(m.extra.leave, Some(Leave { web: "https://b.test/u?i=1".into(), mail: "off@b.test?subject=stop".into(), at_once: true }));
        assert!(m.bulk);
        assert_eq!((m.extra.reply_to.as_str(), m.extra.cc.len(), m.extra.references.len()), ("help@b.test", 2, 2));
        assert_eq!(m.root, "a@b");
        assert!(leave("<http://b.test/u>", "").is_none(), "nothing in the clear");
        let of = |from: &str, more: &str| read(format!("From: {from}\r\n{more}\r\nHi").as_bytes()).unwrap().bulk;
        assert!(of("no-reply@vantage.test", "") && of("root@web.test", "Auto-Submitted: auto-generated\r\n"));
        assert!(!of("dana@a.test", "") && !of("dana@a.test", "Auto-Submitted: no\r\n"));
    }

    #[test]
    fn mail_from_careless_senders_still_reads() {
        assert_eq!(plain("<!DOCTYPE html>\n<html><head><style>a{}</style></head><body><p>Hi</p><p>Tom</p></body></html>"), "Hi\n\nTom");
        assert_eq!(plain("<!--[if gte mso 9]><style acrite=\"true\">.x div { display: block;}</style><![endif]--><table><tr><td>Sale</td></tr></table>").trim(), "Sale");
        assert_eq!(plain("Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 7bit\r\n\r\nToday"), "Today");
        assert_eq!(plain("a < b\nContent-wise: fine"), "a < b\nContent-wise: fine");
        let of = |more: &str| read(format!("From: a@shop.test\r\n{more}\r\nHi").as_bytes()).unwrap().bulk;
        assert!(of("Feedback-ID: 1:2\r\n") && of("X-Mailer: PHPMailer 6\r\n") && of("X-Cron-Env: <SHELL=/bin/sh>\r\n"));
        assert!(!of("X-SG-EID: abc\r\nIn-Reply-To: <1@me>\r\n") && !of("X-Mailer: Apple Mail\r\n"));
    }
}
