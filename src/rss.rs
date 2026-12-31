//! Reading feeds: RSS, Atom and JSON Feed, where a site keeps its feed, and the lists of feeds that other
//! readers write (OPML). Feeds are often not quite right, so this takes what it can and never refuses for a slip.

use mail_parser::DateTime;

use crate::message::{from_html, unescape};
use crate::tls;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    pub title: String,
    /// The site it's from.
    pub site: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// What tells it apart from the feed's others.
    pub key: String,
    pub title: String,
    pub author: String,
    pub url: String,
    pub html: String,
    pub at: Option<i64>,
}

/// One feed on a list from another reader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub url: String,
    pub title: String,
    pub folder: String,
}

/// An element, with what's in it.
#[derive(Debug, Default)]
struct Node<'a> {
    name: String,
    tag: &'a str,
    text: String,
    /// Everything between its tags as it's written.
    raw: &'a str,
    kids: Vec<Node<'a>>,
}

/// How deep elements can be inside each other. A feed is a few deep, and one far past that is up to something.
const DEEP: usize = 60;

impl<'a> Node<'a> {
    fn kid(&self, name: &str) -> Option<&Node<'a>> {
        self.kids.iter().find(|k| k.name == name)
    }

    fn all<'b>(&'b self, name: &'b str) -> impl Iterator<Item = &'b Node<'a>> {
        self.kids.iter().filter(move |k| k.name == name)
    }

    fn said(&self, name: &str) -> String {
        self.kid(name).map(|k| k.text.trim().to_string()).unwrap_or_default()
    }

    fn attr(&self, name: &str) -> String {
        attr(self.tag, name).unwrap_or_default()
    }
}

/// The value of an attribute in a tag.
fn attr(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag.trim_start_matches(|c: char| !c.is_whitespace());
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let end = rest.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(rest.len());
        let (key, after) = rest.split_at(end);
        let after = after.trim_start();
        let Some(v) = after.strip_prefix('=') else {
            rest = if after.len() == rest.len() { "" } else { after };
            continue;
        };
        let v = v.trim_start();
        let (value, next) = match v.chars().next() {
            Some(q @ ('"' | '\'')) => v[1..].split_once(q).unwrap_or((&v[1..], "")),
            _ => v.split_at(v.find(char::is_whitespace).unwrap_or(v.len())),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(unescape(value).trim().to_string());
        }
        rest = next;
    }
}

/// Where a tag ends, minding `>` inside quotes.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find(|(_, c)| match quote {
        Some(q) => {
            if *c == q {
                quote = None;
            }
            false
        }
        None => {
            if matches!(c, '"' | '\'') {
                quote = Some(*c);
            }
            *c == '>'
        }
    }).map(|(i, _)| i)
}

/// The elements of an XML document. One that's closed out of turn closes what's open inside it.
fn tree(xml: &str) -> Node<'_> {
    let mut open: Vec<(Node<'_>, usize)> = vec![(Node::default(), 0)];
    let close = |open: &mut Vec<(Node<'_>, usize)>, _: usize| {
        if let Some((n, _)) = open.pop() && let Some((up, _)) = open.last_mut() {
            up.kids.push(n);
        }
    };
    let mut at = 0;
    while let Some(i) = xml[at..].find('<').map(|i| at + i) {
        if let Some((n, _)) = open.last_mut() && i > at {
            n.text += &unescape(&xml[at..i]);
        }
        let rest = &xml[i..];
        if let Some(c) = rest.strip_prefix("<![CDATA[") {
            let end = c.find("]]>").unwrap_or(c.len());
            if let Some((n, _)) = open.last_mut() {
                n.text += &c[..end];
            }
            at = (i + 9 + end + 3).min(xml.len());
            continue;
        }
        if rest.starts_with("<!--") {
            at = rest.find("-->").map_or(xml.len(), |e| i + e + 3);
            continue;
        }
        // A "<" that begins nothing is only a "<".
        if !rest[1..].starts_with(|c: char| c.is_alphabetic() || matches!(c, '/' | '?' | '!' | '_')) {
            if let Some((n, _)) = open.last_mut() {
                n.text.push('<');
            }
            at = i + 1;
            continue;
        }
        let Some(end) = tag_end(rest) else { break };
        let tag = &rest[1..end];
        at = i + end + 1;
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            if let Some(n) = open.iter().rposition(|(n, _)| n.name == name).filter(|n| *n > 0) {
                while open.len() > n {
                    if let Some((node, from)) = open.last_mut() {
                        node.raw = &xml[*from..i];
                    }
                    close(&mut open, i);
                }
            }
            continue;
        }
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or_default().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let node = Node { name, tag, ..Node::default() };
        if tag.ends_with('/') || open.len() > DEEP {
            if let Some((up, _)) = open.last_mut() {
                up.kids.push(node);
            }
        } else {
            open.push((node, at));
        }
    }
    while open.len() > 1 {
        close(&mut open, xml.len());
    }
    open.pop().map(|(n, _)| n).unwrap_or_default()
}

/// The bytes as text, in the alphabet they say they're in.
pub fn decoded(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // What isn't UTF-8 is nearly always the old Western one, where most bytes are the letter's own number.
        Err(_) => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_lowercase();
            if head.contains("8859-1") || head.contains("1252") {
                const HIGH: [char; 32] = ['€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ'];
                bytes.iter().map(|b| if (0x80..0xa0).contains(b) { HIGH[usize::from(b - 0x80)] } else { char::from(*b) }).collect()
            } else {
                String::from_utf8_lossy(bytes).into_owned()
            }
        }
    }
}

pub fn when(s: &str) -> Option<i64> {
    let s = s.trim();
    let d = if s.as_bytes().get(4) == Some(&b'-') {
        // A day by itself is allowed too.
        let full = if s.len() == 10 { format!("{s}T12:00:00Z") } else { s.to_string() };
        DateTime::parse_rfc3339(&full)
    } else {
        DateTime::parse_rfc822(s)
    }?;
    Some(d.to_timestamp()).filter(|t| *t > 0)
}

/// A title on one line. Some have markup in them, and some only look as if they do.
fn line(s: &str) -> String {
    let s = if s.contains("</") || s.contains('&') || s.contains("<br") { from_html(s) } else { s.to_string() };
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_web(s: &str) -> bool {
    s.starts_with("https://") || s.starts_with("http://")
}

/// A picture, or something to listen to, that goes with a story and isn't in it.
fn with_media(html: String, item: &Node<'_>) -> String {
    let mut out = html;
    let group = item.kid("media:group");
    let media = || item.kids.iter().chain(group.iter().flat_map(|g| g.kids.iter()));
    if out.trim().is_empty() && let Some(d) = media().find(|k| k.name == "media:description") {
        out = d.text.trim().replace('&', "&amp;").replace('<', "&lt;").replace('\n', "<br>");
    }
    let kind = |k: &Node<'_>| format!("{} {}", k.attr("type"), k.attr("medium"));
    if !out.contains("<img") {
        let pic = media().find(|k| k.name == "media:thumbnail")
            .or_else(|| media().find(|k| matches!(k.name.as_str(), "media:content" | "enclosure") && kind(k).contains("image")))
            .map(|k| k.attr("url")).filter(|u| is_web(u));
        if let Some(p) = pic {
            out = format!("<p><img src=\"{}\"></p>{out}", p.replace('"', "%22").replace('&', "&amp;"));
        }
    }
    if let Some(a) = media().find(|k| k.name == "enclosure" && kind(k).contains("audio")).map(|k| k.attr("url")).filter(|u| is_web(u)) {
        out = format!("<p><a href=\"{}\">Listen to this episode</a></p>{out}", a.replace('"', "%22").replace('&', "&amp;"));
    }
    out
}

fn from_rss(root: &Node<'_>, channel: &Node<'_>) -> Doc {
    // The oldest kind keeps its items beside the channel, not in it.
    let items = channel.all("item").chain(root.all("item"));
    Doc {
        title: line(&channel.said("title")),
        site: channel.all("link").map(|l| l.text.trim().to_string()).find(|l| is_web(l)).unwrap_or_default(),
        items: items.map(|i| {
            let guid = i.kid("guid");
            let url = [i.said("link"), i.said("feedburner:origlink")].into_iter().find(|u| is_web(u) || u.starts_with('/'))
                .or_else(|| guid.filter(|g| g.attr("ispermalink") != "false").map(|g| g.text.trim().to_string()).filter(|u| is_web(u))).unwrap_or_default();
            let html = [i.said("content:encoded"), i.said("description")].into_iter().find(|h| !h.is_empty()).unwrap_or_default();
            let title = line(&i.said("title"));
            let at = ["pubdate", "dc:date", "published"].iter().find_map(|n| when(&i.said(n)));
            Item {
                key: [guid.map(|g| g.text.trim().to_string()).unwrap_or_default(), url.clone(), title.clone()].into_iter().find(|k| !k.is_empty()).unwrap_or_default(),
                title,
                author: line(&[i.said("dc:creator"), i.said("itunes:author"), i.said("author")].into_iter().find(|a| !a.is_empty()).unwrap_or_default()),
                html: with_media(html, i),
                url,
                at,
            }
        }).collect(),
    }
}

fn from_atom(feed: &Node<'_>) -> Doc {
    let link = |n: &Node<'_>| {
        let of = |rel: &str| n.all("link").find(|l| l.attr("rel") == rel).map(|l| l.attr("href"));
        of("alternate").or_else(|| of("")).unwrap_or_default()
    };
    let words = |n: &Node<'_>| match n.attr("type").as_str() {
        "xhtml" => n.raw.to_string(),
        "html" | "text/html" => n.text.clone(),
        _ => n.text.replace('&', "&amp;").replace('<', "&lt;"),
    };
    Doc {
        title: feed.kid("title").map(|t| line(&words(t))).unwrap_or_default(),
        site: link(feed),
        items: feed.all("entry").map(|e| {
            let url = link(e);
            let html = [e.kid("content"), e.kid("summary")].into_iter().flatten().map(&words).find(|h| !h.trim().is_empty()).unwrap_or_default();
            let title = e.kid("title").map(|t| line(&words(t))).unwrap_or_default();
            Item {
                key: [e.said("id"), url.clone(), title.clone()].into_iter().find(|k| !k.is_empty()).unwrap_or_default(),
                title,
                author: e.kid("author").map(|a| line(&a.said("name"))).unwrap_or_default(),
                html: with_media(html, e),
                url,
                at: ["published", "updated", "issued", "modified"].iter().find_map(|n| when(&e.said(n))),
            }
        }).collect(),
    }
}

fn from_json(text: &str) -> Option<Doc> {
    let j: serde_json::Value = serde_json::from_str(text).ok()?;
    let s = |v: &serde_json::Value| v.as_str().map(|s| s.trim().to_string()).unwrap_or_default();
    j["version"].as_str().filter(|v| v.contains("jsonfeed.org"))?;
    Some(Doc {
        title: s(&j["title"]),
        site: s(&j["home_page_url"]),
        items: j["items"].as_array()?.iter().map(|i| {
            let url = [s(&i["url"]), s(&i["external_url"])].into_iter().find(|u| is_web(u)).unwrap_or_default();
            let mut html = s(&i["content_html"]);
            if html.is_empty() {
                html = [s(&i["content_text"]), s(&i["summary"])].into_iter().find(|t| !t.is_empty()).unwrap_or_default().replace('&', "&amp;").replace('<', "&lt;").replace('\n', "<br>");
            }
            let id = i["id"].as_str().map_or_else(|| i["id"].to_string(), str::to_string);
            Item {
                key: if id.is_empty() || id == "null" { url.clone() } else { id },
                title: s(&i["title"]),
                author: [s(&i["authors"][0]["name"]), s(&i["author"]["name"])].into_iter().find(|a| !a.is_empty()).unwrap_or_default(),
                url,
                html,
                at: [&i["date_published"], &i["date_modified"]].into_iter().find_map(|d| when(d.as_str()?)),
            }
        }).collect(),
    })
}

/// What a feed says, if it is one. Links in it are made whole, from where it was fetched.
pub fn read(text: &str, from: &str) -> Option<Doc> {
    let mut doc = if text.trim_start().starts_with('{') {
        from_json(text)?
    } else {
        let all = tree(text);
        let root = all.kids.iter().find(|k| matches!(k.name.as_str(), "rss" | "rdf:rdf" | "feed"))?;
        if root.name == "feed" { from_atom(root) } else { from_rss(root, root.kid("channel")?) }
    };
    let whole = |u: &str| if u.is_empty() { String::new() } else { tls::join(from, u).unwrap_or_else(|| u.to_string()) };
    doc.site = whole(&doc.site);
    for i in &mut doc.items {
        i.url = whole(&i.url);
        if i.title.is_empty() {
            i.title = from_html(&i.html).split_whitespace().take(12).collect::<Vec<_>>().join(" ");
        }
        i.html = absolute(&i.html, if i.url.is_empty() { from } else { &i.url });
    }
    doc.items.retain(|i| !i.key.is_empty() && !(i.title.is_empty() && i.html.is_empty()));
    Some(doc)
}

/// A story's page with every picture and link written in full, and pictures that wait for a script put in place.
pub fn absolute(html: &str, base: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        rest = &rest[i..];
        let Some(end) = tag_end(rest) else { break };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or_default().to_ascii_lowercase();
        let quoted = |s: &str| s.replace('&', "&amp;").replace('"', "&quot;");
        match name.as_str() {
            "img" => {
                let src = attr(tag, "src").filter(|s| !s.starts_with("data:") && !s.is_empty());
                let later = ["data-src", "data-lazy-src", "data-original"].iter().find_map(|n| attr(tag, n)).filter(|s| !s.is_empty());
                let Some(s) = later.or(src).and_then(|s| tls::join(base, &s)) else { continue };
                // Marks for trackers and tiny pictures go by the size, so that's kept.
                let size: String = ["width", "height"].iter().filter_map(|n| attr(tag, n).filter(|v| v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty()).map(|v| format!(" {n}=\"{v}\""))).collect();
                out += &format!("<img src=\"{}\"{size}>", quoted(&s));
            }
            "a" => match attr(tag, "href").and_then(|h| tls::join(base, &h)) {
                Some(h) => out += &format!("<a href=\"{}\">", quoted(&h)),
                None => out += "<a>",
            },
            _ => {
                out.push('<');
                out += tag;
                out.push('>');
            }
        }
    }
    out += rest;
    out
}

/// The feeds a site's page names, with what it calls them. Feeds of comments go last.
pub fn named_in(html: &str, base: &str) -> Vec<(String, String)> {
    let low = html.to_ascii_lowercase();
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, _) in low.match_indices("<link") {
        let Some(end) = tag_end(&html[i..]) else { continue };
        let tag = &html[i + 1..i + end];
        let kind = attr(tag, "type").unwrap_or_default().to_lowercase();
        let rel = attr(tag, "rel").unwrap_or_default().to_lowercase();
        if !rel.contains("alternate") || !["rss+xml", "atom+xml", "feed+json"].iter().any(|k| kind.contains(k)) {
            continue;
        }
        if let Some(u) = attr(tag, "href").and_then(|h| tls::join(base, &h)) && out.iter().all(|(x, _)| *x != u) {
            out.push((u, attr(tag, "title").unwrap_or_default()));
        }
    }
    // The same feed in two formats is one feed.
    let bare = |n: &str| n.to_lowercase().split(|c: char| !c.is_alphabetic()).filter(|w| !matches!(*w, "" | "rss" | "atom" | "feed" | "json" | "xml")).collect::<Vec<_>>().join(" ");
    let mut seen = Vec::new();
    out.retain(|(_, n)| {
        let b = bare(n);
        let new = !seen.contains(&b);
        seen.push(b);
        new
    });
    out.sort_by_key(|(u, n)| u.contains("comment") || n.to_lowercase().contains("comment"));
    out
}

/// The main part of a page: the element that holds the most words in paragraphs.
pub fn story_in(html: &str, base: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let mut best: Option<(usize, String)> = None;
    for name in ["article", "main", "body"] {
        for (i, _) in low.match_indices(&format!("<{name}")) {
            let Some(from) = tag_end(&html[i..]).map(|e| i + e + 1) else { continue };
            let end = low[from..].find(&format!("</{name}>")).map_or(html.len(), |e| from + e);
            let mut part = html[from..end].to_string();
            for gone in ["script", "style", "nav", "aside", "footer", "header", "form", "noscript", "button", "iframe", "select", "label", "dialog", "template"] {
                part = crate::web::without(&part, gone, true);
            }
            let words: usize = part.split("<p").skip(1).filter_map(|p| p.split("</p").next()).map(|p| from_html(&format!("<p{p}")).split_whitespace().count()).sum();
            if best.as_ref().is_none_or(|(n, _)| words > *n) {
                best = Some((words, part));
            }
        }
        // A whole page is only used when nothing in it says where the story is.
        if best.as_ref().is_some_and(|(n, _)| *n > 80) {
            break;
        }
    }
    best.filter(|(n, _)| *n > 60).map(|(_, p)| {
        // What stands before the first paragraph or picture is the site's own buttons and labels.
        let low = p.to_ascii_lowercase();
        let from = ["<p>", "<p ", "<figure", "<img", "<picture"].iter().filter_map(|t| low.find(t)).min().unwrap_or(0);
        absolute(&p[from..], base)
    })
}

/// The feeds on a list another reader wrote.
pub fn opml(text: &str) -> Vec<Listed> {
    fn walk(n: &Node<'_>, folder: &str, out: &mut Vec<Listed>) {
        for k in n.all("outline") {
            let name = [k.attr("title"), k.attr("text")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
            let url = k.attr("xmlurl");
            if url.is_empty() {
                walk(k, &name, out);
            } else {
                let url = url.strip_prefix("feed:").unwrap_or(&url).trim_start_matches("//").to_string();
                let url = if let Some(rest) = url.strip_prefix("http://") { format!("https://{rest}") } else if url.contains("://") { url } else { format!("https://{url}") };
                if tls::parts(&url).is_some() && out.iter().all(|l| l.url != url) {
                    out.push(Listed { url, title: name, folder: folder.into() });
                }
            }
        }
    }
    let all = tree(text);
    let mut out = Vec::new();
    if let Some(b) = all.kid("opml").and_then(|o| o.kid("body")) {
        walk(b, "", &mut out);
    }
    out
}

/// The same kind of list, for another reader to take in.
pub fn to_opml(feeds: &[Listed]) -> String {
    let q = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let one = |l: &Listed| format!("<outline type=\"rss\" text=\"{0}\" title=\"{0}\" xmlUrl=\"{1}\"/>\n", q(&l.title), q(&l.url));
    let mut folders: Vec<&str> = feeds.iter().map(|l| l.folder.as_str()).filter(|f| !f.is_empty()).collect();
    folders.sort_unstable();
    folders.dedup();
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n<head><title>Feeds from Letters</title></head>\n<body>\n");
    for f in folders {
        out += &format!("<outline text=\"{0}\" title=\"{0}\">\n", q(f));
        out.extend(feeds.iter().filter(|l| l.folder == f).map(one));
        out += "</outline>\n";
    }
    out.extend(feeds.iter().filter(|l| l.folder.is_empty()).map(one));
    out + "</body>\n</opml>\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "https://blog.test/feed.xml";

    #[test]
    fn rss_is_read_with_its_odd_corners() {
        let x = r#"<?xml version="1.0"?><!-- hi --><rss version="2.0" xmlns:content="c"><channel><title>Saguaro &amp; Sons</title><link>https://blog.test/</link><atom:link href="https://blog.test/feed.xml" rel="self"/>
          <item><title><![CDATA[Vec<T> and you]]></title><link>/posts/1</link><guid isPermaLink="false">a1</guid><pubDate>Wed, 30 Dec 2026 09:15:00 -0700</pubDate><dc:creator>Ann</dc:creator>
            <description>short</description><content:encoded><![CDATA[<p>Long <a href="/more">words</a> <img src="/a.png" onclick="x"> <img data-src="//cdn.test/b.png" src="data:x"></p>]]></content:encoded></item>
          <item><title>A &lt;b&gt;bold&lt;/b&gt; one</title><guid>https://blog.test/2</guid><description>&lt;p&gt;Hi &amp;amp; bye&lt;/p&gt;</description><enclosure url="https://cdn.test/e.mp3" type="audio/mpeg"/></item>
          <item><description>No title, only words that go on for a while so that a few of them do</description><link>https://blog.test/3</link></item><item></item>
        </channel></rss>"#;
        let d = read(x, AT).unwrap();
        assert_eq!((d.title.as_str(), d.site.as_str(), d.items.len()), ("Saguaro & Sons", "https://blog.test/", 3));
        let a = &d.items[0];
        assert_eq!((a.key.as_str(), a.title.as_str(), a.author.as_str(), a.url.as_str(), a.at), ("a1", "Vec<T> and you", "Ann", "https://blog.test/posts/1", Some(1_798_647_300)));
        assert!(a.html.contains(r#"<a href="https://blog.test/more">"#) && a.html.contains(r#"<img src="https://blog.test/a.png">"#) && a.html.contains(r#"<img src="https://cdn.test/b.png">"#) && !a.html.contains("onclick"), "{}", a.html);
        assert_eq!((d.items[1].title.as_str(), d.items[1].url.as_str()), ("A bold one", "https://blog.test/2"));
        assert!(d.items[1].html.contains("Listen to this episode") && d.items[1].html.contains("Hi &amp; bye"), "{}", d.items[1].html);
        assert_eq!(d.items[2].title, "No title, only words that go on for a while so that");
    }

    #[test]
    fn atom_and_json_are_read_too() {
        let x = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title type="html">Notes &amp;amp; more</title><link rel="self" href="https://blog.test/feed.xml"/><link href="https://blog.test/"/>
          <entry><id>tag:1</id><title>One < two</title><link rel="alternate" href="https://blog.test/one"/><updated>2026-12-30T16:15:00Z</updated><author><name>Bo</name></author><content type="xhtml"><div xmlns="x"><p>Hello <em>there</em></p></div></content></entry>
          <entry><id>v</id><title>Video</title><link href="https://blog.test/v"/><published>2026-12-29</published><media:group><media:thumbnail url="https://i.test/t.jpg"/><media:description>About &amp; so on</media:description></media:group></entry></feed>"#;
        let d = read(x, AT).unwrap();
        assert_eq!((d.title.as_str(), d.site.as_str()), ("Notes & more", "https://blog.test/"));
        assert_eq!((d.items[0].author.as_str(), d.items[0].at), ("Bo", Some(1_798_647_300)));
        assert!(d.items[0].html.contains("<p>Hello <em>there</em></p>"));
        assert!(d.items[1].html.contains("https://i.test/t.jpg") && d.items[1].html.contains("About &amp; so on"), "{}", d.items[1].html);
        let j = r#"{"version":"https://jsonfeed.org/version/1.1","title":"J","home_page_url":"https://j.test/","items":[{"id":7,"url":"https://j.test/7","content_text":"a < b","date_published":"2026-12-30T16:15:00Z","authors":[{"name":"Cy"}]}]}"#;
        let d = read(j, "https://j.test/feed.json").unwrap();
        assert_eq!((d.items[0].key.as_str(), d.items[0].author.as_str(), d.items[0].html.as_str()), ("7", "Cy", "a &lt; b"));
        for not in ["<html><body>Hi</body></html>", "", "{}", "<rss>", "<<<>>>", "<rss><channel><item><title>x"] {
            assert!(read(not, AT).is_none_or(|d| d.items.len() < 2), "{not}");
        }
        assert!(read(&"<a>".repeat(200_000), AT).is_none(), "a pit of elements is only skipped");
    }

    #[test]
    fn a_site_says_where_its_feed_is() {
        let h = r#"<head><link rel="alternate" type="application/rss+xml" title="Comments" href="/comments/feed"><link href='/feed' type='application/rss+xml' rel='alternate' title='Blog'><link rel="stylesheet" href="a.css"></head>"#;
        assert_eq!(named_in(h, "https://blog.test/x/")[0], ("https://blog.test/feed".into(), "Blog".into()));
        assert_eq!(named_in(h, "https://blog.test/").len(), 2);
        let two = r#"<link rel=alternate type=application/atom+xml title="Atom 1.0" href=/atom.xml><link rel=alternate type=application/rss+xml title="RSS 2.0" href=/rss.xml>"#;
        assert_eq!(named_in(two, "https://blog.test/"), [("https://blog.test/atom.xml".into(), "Atom 1.0".into())]);
    }

    #[test]
    fn lists_go_out_and_come_back() {
        let l = opml(r#"<opml version="1.0"><body><outline text="Rust &amp; co"><outline text="Blog" xmlUrl="http://blog.test/feed"/></outline><outline title="Two" text="x" xmlUrl="feed://two.test/rss"/><outline text="Bad" xmlUrl="file:///etc"/></body></opml>"#);
        assert_eq!(l, [Listed { url: "https://blog.test/feed".into(), title: "Blog".into(), folder: "Rust & co".into() }, Listed { url: "https://two.test/rss".into(), title: "Two".into(), folder: String::new() }]);
        assert_eq!(opml(&to_opml(&l)), l);
    }

    #[test]
    fn the_story_is_found_on_its_page() {
        let p = "<p>Some words that make up a sentence of a decent length for this.</p>".repeat(10);
        let h = format!("<html><body><nav><p>{}</p></nav><article><header>x</header>{p}<aside>ad</aside></article><footer><p>small</p></footer></body></html>", "menu ".repeat(300));
        let s = story_in(&h, "https://blog.test/1").unwrap();
        assert!(s.contains("decent length") && !s.contains("menu") && !s.contains("ad<"));
        assert!(story_in("<body><p>Hi</p></body>", "https://blog.test/").is_none());
    }

    #[test]
    fn old_alphabets_are_read() {
        assert_eq!(decoded(b"<?xml version='1.0' encoding='iso-8859-1'?>caf\xe9 \x93hi\x94"), "<?xml version='1.0' encoding='iso-8859-1'?>café “hi”");
    }
}
