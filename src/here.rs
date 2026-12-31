//! Which other apps are on this Mac. What only works with one of them isn't shown without it: not in the
//! menus, under ⌘K, in a message's right-click menu, on a page or in the help.

use std::path::Path;

/// Everything here is found by looking for a file, so it's cheap to look again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Here {
    pub manifest: bool,
    pub claude: bool,
    pub raycast: bool,
    /// Something people who write programs have.
    pub tools: bool,
}

impl Here {
    /// As if everything were, for tests and the demo.
    pub const ALL: Self = Self { manifest: true, claude: true, raycast: true, tools: true };
    #[cfg(test)]
    pub const NONE: Self = Self { manifest: false, claude: false, raycast: false, tools: false };

    pub fn look() -> Self {
        let claude = crate::brief::tool().is_some();
        let app = |name: &str| ["/Applications", "/Applications/Setapp"].iter().any(|d| Path::new(d).join(name).exists()) || std::env::var_os("HOME").is_some_and(|h| Path::new(&h).join("Applications").join(name).exists());
        let one = |all: &[&str]| all.iter().any(|p| Path::new(p).exists());
        Self {
            manifest: Path::new(crate::board::TOOL).exists(),
            claude,
            raycast: app("Raycast.app"),
            tools: claude || app("Xcode.app") || app("Visual Studio Code.app") || one(&["/Library/Developer/CommandLineTools", "/opt/homebrew/bin/gh", "/usr/local/bin/gh"]),
        }
    }

    /// Whether what a command needs is here. `asks` is when there's an AI to ask, and `sums` when this Mac sums up conversations by itself.
    pub fn fits(self, id: &str, asks: bool, sums: bool) -> bool {
        match id {
            "to-board" => self.manifest,
            "gist" => asks || sums,
            "compare" | "make-brief" | "brief" | "write-for-me" | "facts" => asks,
            "fix" => self.claude,
            _ => true,
        }
    }

    /// Whether a line of help is about something that's here.
    pub fn covers(self, line: &str) -> bool {
        (self.manifest || !line.contains("Manifest")) && (self.raycast || !line.contains("Raycast")) && (self.claude || !line.contains("Open in Claude Code"))
    }
}
