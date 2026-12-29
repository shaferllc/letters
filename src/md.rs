//! Formatting while writing: `**bold**`, `*italic*`, `` `code` ``, links, lists, headings and quotes.
//! A message with none of it goes as plain text, as it always has. One with some goes both ways,
//! and what Preview shows is what the formatted one says.

use rune::TextEdit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bit {
    Text(String),
    Bold(Vec<Bit>),
    Italic(Vec<Bit>),
    Code(String),
    Link(String, String),
    /// An attached picture, by its name.
    Picture(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Lines that go together. Each keeps its own line, since that's how people write mail.
    Lines(Vec<Vec<Bit>>),
    Heading(usize, Vec<Bit>),
    /// A number to start from, or none for bullets.
    List(Option<usize>, Vec<Vec<Bit>>),
    Code(String),
    Quote(Vec<Vec<Bit>>),
    /// The first row is the headings.
    Table(Vec<Vec<Vec<Bit>>>),
}

fn wordy(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Where a mark that opened at the start of `s` closes, if it does. Marks hug the words they're on,
/// so `2 * 3 * 4` and `snake_case_name` are left alone.
fn closes(s: &str, mark: &str) -> Option<usize> {
    if s.chars().next().is_none_or(char::is_whitespace) || s.starts_with(mark) {
        return None;
    }
    // Three in a row close an italic first, then the bold around it.
    let last = |i: usize| if mark.len() == 2 && s[i + 2..].starts_with('*') { i + 1 } else { i };
    s.match_indices(mark).map(|(i, _)| last(i)).find(|&i| {
        let after = &s[i + mark.len()..];
        // One of a pair isn't one on its own.
        let paired = mark.len() == 1 && (after.starts_with(mark) || s[..i].ends_with(mark));
        i > 0 && !paired && !s[..i].ends_with(char::is_whitespace) && !wordy(after.chars().next())
    })
}

fn address(url: &str) -> bool {
    let url = url.to_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|s| url.len() > s.len() && url.starts_with(s)) && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Reads one line.
pub fn bits(line: &str) -> Vec<Bit> {
    let mut out: Vec<Bit> = Vec::new();
    let mut plain = String::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let found = match c {
            '`' => rest[1..].find('`').filter(|n| *n > 0).map(|n| (Bit::Code(rest[1..=n].into()), n + 2)),
            '*' | '_' if !wordy(plain.chars().next_back()) => {
                let wide = rest.strip_prefix("**").and_then(|r| closes(r, "**").map(|n| (Bit::Bold(bits(&r[..n])), n + 4)));
                wide.or_else(|| closes(&rest[1..], if c == '*' { "*" } else { "_" }).map(|n| (Bit::Italic(bits(&rest[1..=n])), n + 2)))
            }
            '!' if rest.starts_with("![") => rest.find(']').filter(|n| is_picture_name(&rest[2..*n])).map(|n| (Bit::Picture(rest[2..n].into()), n + 1)),
            '[' => rest.find("](").and_then(|mid| {
                let end = rest[mid..].find(')')? + mid;
                let (name, url) = (&rest[1..mid], &rest[mid + 2..end]);
                (!name.trim().is_empty() && !name.contains('[') && address(url)).then(|| (Bit::Link(name.into(), url.into()), end + 1))
            }),
            'h' if !wordy(plain.chars().next_back()) && address(rest.split(char::is_whitespace).next().unwrap_or_default()) => {
                let url = rest.split(char::is_whitespace).next().unwrap_or_default().trim_end_matches(['.', ',', ')', ';', ':', '!', '?', '>', '"', '*', '_']);
                address(url).then(|| (Bit::Link(url.into(), url.into()), url.len()))
            }
            _ => None,
        };
        match found {
            Some((bit, n)) => {
                if !plain.is_empty() {
                    out.push(Bit::Text(std::mem::take(&mut plain)));
                }
                out.push(bit);
                rest = &rest[n..];
            }
            None => {
                plain.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !plain.is_empty() {
        out.push(Bit::Text(plain));
    }
    out
}

/// Whether a name is a picture's, so other things in brackets stay as they were typed.
fn is_picture_name(s: &str) -> bool {
    !s.contains(['[', '\n']) && crate::ink::is_picture(std::path::Path::new(s))
}

/// The pictures a message has in its text.
pub fn pictures(text: &str) -> Vec<String> {
    text.match_indices("![").filter_map(|(i, _)| {
        let r = &text[i + 2..];
        r.find(']').map(|n| &r[..n]).filter(|n| is_picture_name(n)).map(Into::into)
    }).collect()
}

/// What a picture is called inside a message.
pub fn cid(name: &str) -> String {
    format!("{:x}@letters", crate::provider::id("", name))
}

/// The cells of a line in a table, which starts and ends with a bar.
fn cells(line: &str) -> Option<Vec<&str>> {
    let l = line.trim();
    let inside = l.strip_prefix('|')?.strip_suffix('|')?;
    Some(inside.split('|').map(str::trim).collect())
}

fn is_rule(line: &str) -> bool {
    cells(line).is_some_and(|c| c.iter().all(|c| c.len() >= 3 && c.trim_matches(':').bytes().all(|b| b == b'-')))
}

fn item(line: &str) -> Option<(Option<usize>, &str)> {
    let l = line.trim_start();
    if let Some(r) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
        return Some((None, r.trim()));
    }
    // A box, ticked or not, is a line of a list too.
    if l.starts_with("☐ ") || l.starts_with("☑ ") {
        return Some((None, l.trim_end()));
    }
    let (n, r) = l.split_once(". ")?;
    (n.len() < 4).then(|| n.parse().ok()).flatten().map(|n| (Some(n), r.trim()))
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let n = line.bytes().take_while(|b| *b == b'#').count();
    (1..=3).contains(&n).then(|| line[n..].strip_prefix(' ')).flatten().filter(|r| !r.trim().is_empty()).map(|r| (n, r.trim()))
}

pub fn read(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut lines = text.lines().peekable();
    // Whether the last line was blank, which ends whatever was going.
    let mut fresh = true;
    while let Some(l) = lines.next() {
        if l.trim().is_empty() {
            fresh = true;
            continue;
        }
        if l.trim_start().starts_with("```") {
            // One that never ends is only three marks.
            let rest: Vec<&str> = lines.clone().take_while(|l| l.trim() != "```").collect();
            if lines.clone().any(|l| l.trim() == "```") {
                lines.nth(rest.len());
                out.push(Block::Code(rest.join("\n")));
                fresh = true;
                continue;
            }
        }
        if let Some(first) = cells(l).filter(|_| lines.peek().is_some_and(|n| is_rule(n))) {
            lines.next();
            let wide = first.len();
            let mut rows = vec![first.into_iter().map(bits).collect::<Vec<_>>()];
            while let Some(c) = lines.peek().and_then(|l| cells(l)) {
                rows.push((0..wide).map(|i| bits(c.get(i).copied().unwrap_or_default())).collect());
                lines.next();
            }
            out.push(Block::Table(rows));
            fresh = true;
        } else if let Some((n, r)) = heading(l) {
            out.push(Block::Heading(n, bits(r)));
            fresh = true;
        } else if let Some((from, r)) = item(l) {
            match out.last_mut() {
                Some(Block::List(f, all)) if f.is_some() == from.is_some() => all.push(bits(r)),
                _ => out.push(Block::List(from, vec![bits(r)])),
            }
            fresh = true;
        } else if let Some(r) = l.strip_prefix('>') {
            let b = bits(r.trim());
            match out.last_mut() {
                Some(Block::Quote(all)) if !fresh => all.push(b),
                _ => out.push(Block::Quote(vec![b])),
            }
            fresh = false;
        } else {
            let b = bits(l.trim_end());
            match out.last_mut() {
                Some(Block::Lines(all)) if !fresh => all.push(b),
                _ => out.push(Block::Lines(vec![b])),
            }
            fresh = false;
        }
    }
    out
}

/// Whether there's any formatting. A bare link isn't: mail apps make those clickable themselves.
pub fn is_formatted(text: &str) -> bool {
    let plain = |all: &[Bit]| all.iter().all(|b| matches!(b, Bit::Text(_)) || matches!(b, Bit::Link(a, u) if a == u));
    read(text).iter().any(|b| match b {
        Block::Lines(all) => !all.iter().all(|l| plain(l)),
        _ => true,
    })
}

fn safe(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn html_bits(all: &[Bit]) -> String {
    all.iter().map(|b| match b {
        Bit::Text(s) => safe(s),
        Bit::Bold(i) => format!("<b>{}</b>", html_bits(i)),
        Bit::Italic(i) => format!("<i>{}</i>", html_bits(i)),
        Bit::Code(s) => format!("<code style=\"font-family:ui-monospace,Menlo,Consolas,monospace;font-size:13px;background:#f2f3f5;border-radius:4px;padding:1px 4px\">{}</code>", safe(s)),
        Bit::Picture(name) => format!("<img src=\"cid:{}\" alt=\"{}\" style=\"max-width:100%;height:auto;border-radius:6px\">", cid(name), safe(name)),
        Bit::Link(s, u) => format!("<a href=\"{}\">{}</a>", safe(u), safe(s)),
    }).collect()
}

fn html_lines(all: &[Vec<Bit>]) -> String {
    all.iter().map(|l| html_bits(l)).collect::<Vec<_>>().join("<br>\n")
}

fn boxed(line: &[Bit]) -> bool {
    matches!(line.first(), Some(Bit::Text(s)) if s.starts_with(['☐', '☑']))
}

pub fn html(text: &str) -> String {
    read(text).iter().map(|b| match b {
        Block::Lines(all) => format!("<p style=\"margin:0 0 14px\">{}</p>\n", html_lines(all)),
        Block::Heading(n, h) => format!("<p style=\"margin:18px 0 8px;font-weight:bold;font-size:{}px\">{}</p>\n", [20, 17, 15][n - 1], html_bits(h)),
        Block::List(from, all) => {
            let (open, close) = from.map_or(("<ul style=\"margin:0 0 14px;padding-left:24px\">".to_string(), "</ul>"), |n| (format!("<ol start=\"{n}\" style=\"margin:0 0 14px;padding-left:24px\">"), "</ol>"));
            let (open, close) = if from.is_none() && all.iter().all(|l| boxed(l)) { ("<ul style=\"margin:0 0 14px;padding-left:4px;list-style:none\">".to_string(), "</ul>") } else { (open, close) };
            format!("{open}{}{close}\n", all.iter().map(|i| format!("<li style=\"margin:0 0 4px\">{}</li>", html_bits(i))).collect::<String>())
        }
        Block::Code(s) => format!("<pre style=\"margin:0 0 14px;padding:10px 12px;background:#f2f3f5;border-radius:6px;font:13px/1.5 ui-monospace,Menlo,Consolas,monospace;white-space:pre-wrap\">{}</pre>\n", safe(s)),
        Block::Table(rows) => {
            let row = |cells: &[Vec<Bit>], tag: &str, how: &str| cells.iter().map(|c| format!("<{tag} style=\"border:1px solid #d5d8dd;padding:6px 10px;text-align:left;{how}\">{}</{tag}>", html_bits(c))).collect::<String>();
            let body: String = rows[1..].iter().map(|r| format!("<tr>{}</tr>", row(r, "td", ""))).collect();
            format!("<table style=\"border-collapse:collapse;margin:0 0 14px\"><tr>{}</tr>{body}</table>\n", row(&rows[0], "th", "background:#f2f3f5"))
        }
        Block::Quote(all) => format!("<blockquote style=\"margin:0 0 14px;padding-left:12px;border-left:3px solid #c8ccd2;color:#555\">{}</blockquote>\n", html_lines(all)),
    }).collect()
}

/// A whole message: what was written, the signature, and what it answers.
pub fn page(own: &str, sign: &str, quoted: &str) -> String {
    let lines = |s: &str| safe(s).lines().collect::<Vec<_>>().join("<br>\n");
    let mut out = format!("<div style=\"font:15px/1.5 -apple-system,'Segoe UI',Roboto,Helvetica,Arial,sans-serif\">\n{}", html(own));
    if !sign.is_empty() {
        out += &format!("<p style=\"margin:0 0 14px;color:#666\">{}</p>\n", lines(sign));
    }
    // An answer's lines are marked, all but the one saying whose they are.
    match quoted.split_once("\n>") {
        Some((who, rest)) if who.starts_with("On ") => {
            let rest: Vec<&str> = rest.lines().enumerate().map(|(i, l)| if i == 0 { l } else { l.strip_prefix('>').unwrap_or(l) }).map(|l| l.strip_prefix(' ').unwrap_or(l)).collect();
            out += &format!("<div style=\"color:#666\">{}</div>\n<blockquote style=\"margin:6px 0 0;padding-left:12px;border-left:2px solid #c8ccd2;color:#555\">{}</blockquote>\n", lines(who), lines(&rest.join("\n")));
        }
        _ if !quoted.is_empty() => out += &format!("<div style=\"color:#555\">{}</div>\n", lines(quoted)),
        _ => {}
    }
    out + "</div>"
}

/// The words without the marks, for whoever reads mail as plain text.
pub fn plain(text: &str) -> String {
    fn words(all: &[Bit]) -> String {
        all.iter().map(|b| match b {
            Bit::Text(s) | Bit::Code(s) => s.clone(),
            Bit::Bold(i) | Bit::Italic(i) => words(i),
            Bit::Picture(n) => format!("[Picture: {n}]"),
            Bit::Link(s, u) if s == u => s.clone(),
            Bit::Link(s, u) => format!("{s} ({u})"),
        }).collect()
    }
    let lines = |all: &[Vec<Bit>], mark: &str| all.iter().map(|l| format!("{mark}{}", words(l))).collect::<Vec<_>>().join("\n");
    read(text).iter().map(|b| match b {
        Block::Lines(all) => lines(all, ""),
        Block::Heading(_, h) => words(h),
        Block::List(None, all) if all.iter().all(|l| boxed(l)) => lines(all, ""),
        Block::List(None, all) => lines(all, "- "),
        Block::Table(rows) => {
            let all: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|c| words(c)).collect()).collect();
            let wide: Vec<usize> = (0..all[0].len()).map(|i| all.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
            all.iter().map(|r| r.iter().zip(&wide).map(|(c, w)| format!("{c:<w$}")).collect::<Vec<_>>().join("  ").trim_end().to_string()).collect::<Vec<_>>().join("\n")
        }
        Block::List(Some(n), all) => all.iter().enumerate().map(|(i, l)| format!("{}. {}", n + i, words(l))).collect::<Vec<_>>().join("\n"),
        Block::Code(s) => s.clone(),
        Block::Quote(all) => lines(all, "> "),
    }).collect::<Vec<_>>().join("\n\n")
}

/// What a button puts around the words picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Code,
    Link,
    List,
    Todo,
    Table,
}

/// Marks the words picked, or takes the marks off. With none picked, puts the marks in with the
/// caret between them.
pub fn mark(e: &mut TextEdit, m: Mark) {
    let (from, to) = (e.anchor.min(e.focus).min(e.text.len()), e.anchor.max(e.focus).min(e.text.len()));
    let text = e.text.to_string();
    let picked = &text[from..to];
    if m == Mark::Table {
        let gap = if text[..from].is_empty() || text[..from].ends_with("\n\n") { "" } else if text[..from].ends_with('\n') { "\n" } else { "\n\n" };
        e.insert(&format!("{gap}| Item | Amount |\n| --- | --- |\n|  |  |\n|  |  |\n"));
        let at = from + gap.len() + 2;
        return e.set_selection(at, at + 4);
    }
    if m == Mark::Todo {
        let start = text[..from].rfind('\n').map_or(0, |i| i + 1);
        let end = text[to..].find('\n').map_or(text.len(), |i| to + i);
        let all: Vec<&str> = text[start..end].split('\n').collect();
        let on = all.iter().any(|l| l.starts_with(['☐', '☑']));
        let new = all.iter().map(|l| if on { l.trim_start_matches(['☐', '☑']).trim_start().to_string() } else { format!("☐ {}", l.strip_prefix("- ").unwrap_or(l)) }).collect::<Vec<_>>().join("\n");
        e.set_selection(start, end);
        e.insert(&new);
        return e.set_selection(start + new.len(), start + new.len());
    }
    if m == Mark::List {
        let start = text[..from].rfind('\n').map_or(0, |i| i + 1);
        let end = text[to..].find('\n').map_or(text.len(), |i| to + i);
        let lines: Vec<&str> = text[start..end].split('\n').collect();
        let listed = lines.iter().all(|l| l.starts_with("- ") || l.trim().is_empty()) && lines.iter().any(|l| l.starts_with("- "));
        let new = lines.iter().map(|l| if listed { l.strip_prefix("- ").unwrap_or(l).to_string() } else if l.trim().is_empty() && lines.len() > 1 { (*l).to_string() } else { format!("- {l}") }).collect::<Vec<_>>().join("\n");
        let one = lines.len() == 1;
        let caret = start + new.len();
        e.set_selection(start, end);
        e.insert(&new);
        return if one { e.set_selection(caret, caret) } else { e.set_selection(start, caret) };
    }
    if m == Mark::Link {
        // A copied address goes where addresses go, and the words before it.
        let (new, at) = if address(picked.trim()) { (format!("[]({})", picked.trim()), from + 1..from + 1) } else {
            let url = from + 1 + picked.len() + 2;
            (format!("[{picked}](https://)"), if picked.is_empty() { from + 1..from + 1 } else { url..url + 8 })
        };
        e.insert(&new);
        return e.set_selection(at.start, at.end);
    }
    let w = match m {
        Mark::Bold => "**",
        Mark::Code => "`",
        _ => "*",
    };
    // Spaces at the ends stay outside, since marks have to touch the words.
    let (lead, trail) = (picked.len() - picked.trim_start().len(), picked.len() - picked.trim_end().len());
    let inner = picked.trim();
    let n = w.len();
    let around = |s: &str, at: usize, end: usize| {
        let (b, a) = (&s[..at], &s[end..]);
        // A single star beside another is half of a bold one.
        b.ends_with(w) && a.starts_with(w) && (n > 1 || (!b.ends_with("**") || b.ends_with("***")))
    };
    if !inner.is_empty() && around(&text, from + lead, to - trail) {
        e.set_selection(from + lead - n, to - trail + n);
        e.insert(inner);
        return e.set_selection(from + lead - n, from + lead - n + inner.len());
    }
    if inner.is_empty() {
        e.insert(&format!("{picked}{w}{w}"));
        let at = to + n;
        return e.set_selection(at, at);
    }
    let (a, b) = (&picked[..lead], &picked[picked.len() - trail..]);
    e.insert(&format!("{a}{w}{inner}{w}{b}"));
    e.set_selection(from + lead + n, from + lead + n + inner.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Bit {
        Bit::Text(s.into())
    }

    #[test]
    fn ordinary_writing_isnt_formatting() {
        for s in ["Hi Priya,\n\nBoth are done.\nThanks", "2 * 3 * 4 = 24", "see snake_case_name and __init__.py's", "a*b*c", "#1 pick, #tag", "Costs $5 - $6", "Look at https://a.test/x_y_z.", "[note] (later)", "```", "3.5 and 4. fine", "-- \nTom", "`", "**", "* * *x"] {
            assert!(!is_formatted(s) || s == "* * *x", "{s}");
        }
        for s in ["**Yes**", "a *little* one", "`npm i`", "[the page](https://a.test)", "- one\n- two", "1. one", "# Plan", "> said", "```\nx\n```"] {
            assert!(is_formatted(s), "{s}");
        }
    }

    #[test]
    fn marks_become_what_they_mean() {
        assert_eq!(bits("a **b *c*** d"), [t("a "), Bit::Bold(vec![t("b "), Bit::Italic(vec![t("c")])]), t(" d")]);
        assert_eq!(bits("(*yes*), `a*b*`"), [t("("), Bit::Italic(vec![t("yes")]), t("), "), Bit::Code("a*b*".into())]);
        assert_eq!(bits("[x](javascript:alert)"), [t("[x](javascript:alert)")], "only links to somewhere");
        assert_eq!(bits("go to https://a.test/b, ok"), [t("go to "), Bit::Link("https://a.test/b".into(), "https://a.test/b".into()), t(", ok")]);
        assert_eq!(bits("é **ü**"), [t("é "), Bit::Bold(vec![t("ü")])]);
        assert_eq!(read("One\ntwo\n\n- a\n- b\n\n3. c").len(), 3);
        assert_eq!(read("```\nlet x = 1;\n\n**no**\n```\nafter"), [Block::Code("let x = 1;\n\n**no**".into()), Block::Lines(vec![vec![t("after")]])]);
    }

    #[test]
    fn tables_boxes_and_pictures_read_right_both_ways() {
        let said = "| Item | Amount |\n| --- | --- |\n| Desk | **$40** |\n| Lamp |\n\n☐ Paint\n☑ Sand\n\n![Shot 1.png]\n\nSee ![not a picture]";
        let all = read(said);
        assert!(matches!(&all[0], Block::Table(r) if r.len() == 3 && r.iter().all(|r| r.len() == 2)), "{all:?}");
        assert!(matches!(&all[1], Block::List(None, l) if l.len() == 2));
        assert_eq!(all[2], Block::Lines(vec![vec![Bit::Picture("Shot 1.png".into())]]));
        assert_eq!(all[3], Block::Lines(vec![vec![t("See ![not a picture]")]]));
        let h = html(said);
        assert!(h.contains("<td") && h.contains("<b>$40</b>") && h.contains(&format!("cid:{}", cid("Shot 1.png"))) && h.contains("list-style:none"), "{h}");
        assert_eq!(plain(said), "Item  Amount\nDesk  $40\nLamp\n\n☐ Paint\n☑ Sand\n\n[Picture: Shot 1.png]\n\nSee ![not a picture]");
        assert!(!is_formatted("a | b | c") && !is_formatted("| only one line |"));
    }

    #[test]
    fn nothing_typed_becomes_html_of_its_own() {
        let h = page("**<b>** & \"[a](https://a.test/?x=1&y=\\\"2)", "Tom <t@a.test>", "On Monday, Priya wrote:\n> Hi <Tom>\n> \n> Bye\n");
        assert!(!h.contains("<Tom>") && !h.contains("<t@a.test>") && h.contains("<b>&lt;b&gt;</b>"), "{h}");
        assert!(h.contains("wrote:</div>") && h.contains("Hi &lt;Tom&gt;<br>") && !h.contains("&gt; Hi"), "{h}");
        assert_eq!(plain("**Hi** [x](https://a.test)\n\n1. a\n2. *b*"), "Hi x (https://a.test)\n\n1. a\n2. b");
    }

    #[test]
    fn buttons_mark_what_is_picked_and_unmark_it() {
        let with = |s: &str, a: usize, b: usize, m: Mark| {
            let mut e = TextEdit::new(s);
            e.set_selection(a, b);
            mark(&mut e, m);
            (e.text.to_string(), e.anchor.min(e.focus), e.anchor.max(e.focus), e)
        };
        let (s, a, b, mut e) = with("say yes now", 4, 7, Mark::Bold);
        assert_eq!((s.as_str(), a, b), ("say **yes** now", 6, 9));
        mark(&mut e, Mark::Italic);
        assert_eq!(e.text.to_string(), "say ***yes*** now");
        mark(&mut e, Mark::Italic);
        mark(&mut e, Mark::Bold);
        assert_eq!(e.text.to_string(), "say yes now");
        assert_eq!(with("say yes now", 7, 3, Mark::Bold).0, "say **yes** now", "spaces stay outside");
        assert_eq!(with("hi ", 3, 3, Mark::Bold).1, 5);
        let (s, a, b, _) = with("see the page", 8, 12, Mark::Link);
        assert_eq!((s.as_str(), &s[a..b]), ("see the [page](https://)", "https://"));
        assert_eq!(with("https://a.test", 0, 14, Mark::Link).0, "[](https://a.test)");
        let (s, _, _, mut e) = with("a\nb\nc", 2, 5, Mark::List);
        assert_eq!(s, "a\n- b\n- c");
        mark(&mut e, Mark::List);
        assert_eq!(e.text.to_string(), "a\nb\nc");
        assert_eq!(with("", 0, 0, Mark::List).0, "- ");
    }
}
