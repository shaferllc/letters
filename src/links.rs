//! Web addresses in plain text, made short enough to read around.

use std::ops::Range;

/// The most of an address to show.
const MOST: usize = 44;

/// Text with its long addresses cut down to the site and how they begin, and where each one goes.
/// The site is always shown whole, so it's plain where a link leads.
pub fn shorten(text: &str) -> (String, Vec<(Range<usize>, String)>) {
    let (mut out, mut links, mut rest) = (String::with_capacity(text.len()), Vec::new(), text);
    while let Some(i) = [rest.find("https://"), rest.find("http://")].into_iter().flatten().min() {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | ']' | '}' | '\u{200b}')).unwrap_or(rest.len());
        let mut url = &rest[..end];
        // A mark after an address isn't part of it, and neither is the bracket around one.
        while let Some(c) = url.chars().last().filter(|c| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '’') || (*c == ')' && url.matches('(').count() < url.matches(')').count())) {
            url = &url[..url.len() - c.len_utf8()];
        }
        let bare = url.split_once("://").map_or(url, |(_, r)| r);
        let site = bare.split(['/', '?', '#']).next().unwrap_or_default();
        if site.is_empty() {
            out.push_str(url);
            rest = &rest[url.len()..];
            // An empty address would be found again for ever.
            continue;
        }
        let from = out.len();
        // Someone's name before an @ can pass for the site, so that kind is shown whole.
        if url.chars().count() <= MOST || site.contains('@') {
            out.push_str(url);
        } else {
            out.push_str(site);
            let room = MOST.saturating_sub(site.chars().count()).max(1);
            let path: String = bare[site.len()..].chars().take(room).collect();
            out.push_str(&path);
            out.push('…');
        }
        links.push((from..out.len(), url.to_string()));
        rest = &rest[url.len()..];
    }
    out.push_str(rest);
    (out, links)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_addresses_are_cut_and_still_lead_there() {
        let long = "https://dashboard.stripe.com/receipts/invoices/CAcQARoXChVhY2N0XzFNRXhROUJqSVFyUlFudXg/pdf?s=em";
        let (s, l) = shorten(&format!("Download receipt ({long}) and more."));
        assert_eq!(s, "Download receipt (dashboard.stripe.com/receipts/invoices/CAcQA…) and more.");
        assert_eq!(l[0].1, long);
        assert_eq!(&s[l[0].0.clone()], "dashboard.stripe.com/receipts/invoices/CAcQA…");
        let (s, l) = shorten("See https://a.test/x. Or http://b.test/(c), ok");
        assert_eq!(s, "See https://a.test/x. Or http://b.test/(c), ok");
        assert_eq!(l.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["https://a.test/x", "http://b.test/(c)"]);
        assert_eq!(shorten("nothing http:// here https://").1, []);
        let sly = format!("https://paypal.com@evil.test/{}", "a".repeat(60));
        assert_eq!(shorten(&sly).0, sly);
    }
}
