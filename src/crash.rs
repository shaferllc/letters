//! When Letters closes by itself: a few lines about where, kept on this Mac, and offered as a report the next
//! time it opens. It's shown whole before anything is sent, and nothing is sent without a press on GitHub too.

use std::path::{Path, PathBuf};

use rune::TextEdit;

use crate::app::App;
use crate::wish::{Kind, Wish};

fn file() -> Option<PathBuf> {
    crate::app::folder().map(|d| d.join("closed.txt"))
}

/// A failure's words without anything that could have come from mail: whatever is quoted, and all after it.
fn plain(said: &str) -> String {
    let end = said.find(['`', '"', '“', '\'', '\n']).unwrap_or(said.len());
    let s = said[..end].split("value:").next().unwrap_or_default();
    s.trim().trim_end_matches([':', ';', ',']).chars().take(160).collect()
}

/// Writes down where Letters failed, if it does.
pub fn watch() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let said = p.payload().downcast_ref::<&str>().map(ToString::to_string).or_else(|| p.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let place = p.location().map(|l| format!("{}:{}", l.file().rsplit("/src/").next().unwrap_or_default(), l.line())).unwrap_or_default();
        if let Some(f) = file() {
            std::fs::write(f, format!("{}\nLetters {}\n{place}\n{}\n", crate::app::now(), crate::updates::VERSION, plain(&said))).ok();
        }
        before(p);
    }));
}

/// What macOS wrote about it: the kind of failure, and which parts of the app it was in.
fn from_macos(text: &str) -> Option<String> {
    let (_, body) = text.split_once('\n')?;
    let j: serde_json::Value = serde_json::from_str(body).ok()?;
    let s = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let mut out = vec![format!("{} {}", s(&j["exception"]["type"]), s(&j["exception"]["signal"])).trim().to_string()];
    let thread = j["threads"].as_array()?.iter().find(|t| t["triggered"] == true)?;
    for f in thread["frames"].as_array()?.iter().take(10) {
        let image = f["imageIndex"].as_u64().and_then(|i| usize::try_from(i).ok()).map(|i| s(&j["usedImages"][i]["name"])).unwrap_or_default();
        let symbol = s(&f["symbol"]);
        out.push(if symbol.is_empty() { format!("{image} +{}", f["imageOffset"]) } else { format!("{image} {symbol}") });
    }
    Some(out.join("\n"))
}

/// The newest report macOS has about Letters since a time.
fn newest(dir: &Path, since: i64) -> Option<(i64, PathBuf)> {
    std::fs::read_dir(dir).ok()?.flatten().map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "ips") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Letters-")))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64, p)))
        .filter(|(at, _)| *at > since).max()
}

/// What's known about the last time, from both.
fn told(own: Option<&str>, macos: Option<&str>) -> Option<String> {
    let own = own.map(|o| o.lines().skip(1).collect::<Vec<_>>().join("\n")).filter(|o| !o.trim().is_empty());
    match (own, macos.and_then(from_macos)) {
        (None, None) => None,
        (a, b) => Some([a, b].into_iter().flatten().collect::<Vec<_>>().join("\n")),
    }
}

impl App {
    /// Offers a report if Letters closed by itself last time. Each is offered once.
    pub fn look_for_crash(&mut self) {
        if cfg!(test) || self.lock.on {
            return;
        }
        let looked: i64 = self.store.setting("crash looked").and_then(|s| s.parse().ok()).unwrap_or(0);
        self.store.set_setting("crash looked", &crate::app::now().to_string()).ok();
        let Some(f) = file() else { return };
        let own = std::fs::read_to_string(&f).ok();
        std::fs::remove_file(&f).ok();
        // Before the first look there's no telling which are old.
        let macos = std::env::var_os("HOME").filter(|_| looked > 0).and_then(|h| newest(&PathBuf::from(h).join("Library/Logs/DiagnosticReports"), looked)).and_then(|(_, p)| std::fs::read_to_string(p).ok());
        if let Some(about) = told(own.as_deref(), macos.as_deref()) {
            self.offer_report(&about);
        }
    }

    pub fn offer_report(&mut self, about: &str) {
        self.wish = Some(Wish {
            screen: "Letters".into(),
            kind: Kind::Problem,
            title: TextEdit::new("It closed by itself"),
            more: TextEdit::new(format!("What I was doing: \n\n{about}")),
            crashed: true,
            ..Wish::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_quoted_is_kept() {
        assert_eq!(plain("byte index 5 is not a char boundary; it is inside 'é' (bytes 4..6) of `Dear Ann, the gate code`"), "byte index 5 is not a char boundary; it is inside");
        assert_eq!(plain("called `Result::unwrap()` on an `Err` value: Bad(\"ann@a.test\")"), "called");
        assert_eq!(plain("index out of bounds: the len is 3 but the index is 5"), "index out of bounds: the len is 3 but the index is 5");
        assert_eq!(plain("no such mail value: 12 Main St"), "no such mail");
    }

    #[test]
    fn both_accounts_of_it_are_read() {
        let ips = "{\"app_name\":\"Letters\"}\n{\"exception\":{\"type\":\"EXC_CRASH\",\"signal\":\"SIGABRT\"},\"usedImages\":[{\"name\":\"Letters\"},{\"name\":\"libsystem_c.dylib\"}],\"threads\":[{\"frames\":[]},{\"triggered\":true,\"frames\":[{\"imageIndex\":1,\"symbol\":\"abort\",\"imageOffset\":1},{\"imageIndex\":0,\"imageOffset\":4242}]}]}";
        assert_eq!(told(Some("17\nLetters 1\napp.rs:9\nindex\n"), Some(ips)).unwrap(), "Letters 1\napp.rs:9\nindex\nEXC_CRASH SIGABRT\nlibsystem_c.dylib abort\nLetters +4242");
        assert_eq!(told(None, None), None);
        assert_eq!(told(None, Some("nonsense")), None);
    }
}
