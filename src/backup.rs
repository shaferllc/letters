//! A copy each day of what can't be fetched again: settings, rules, checklists and what the junk
//! filter has learned. Mail isn't in it, and neither are passwords.

use std::path::{Path, PathBuf};

use rune::LocalTime;

use crate::app::{App, folder, now};

const KEEP: usize = 14;

fn dir() -> Option<PathBuf> {
    folder().map(|f| f.join("backups"))
}

fn name(at: i64) -> String {
    let t = LocalTime::at(at * 1000);
    format!("settings-{:04}-{:02}-{:02}.json", t.year, t.month, t.day)
}

/// The backups in a folder, newest first.
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("settings-") && n.to_string_lossy().ends_with(".json"))).collect();
    all.sort();
    all.reverse();
    all
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(path))?;
    let part = path.with_extension("part");
    std::fs::write(&part, text)?;
    // Whole or not at all, so a crash can't leave half of one.
    std::fs::rename(&part, path)
}

impl App {
    /// Makes the day's backup if there isn't one.
    pub fn back_up_if_due(&self) {
        if cfg!(test) || self.practice || self.kept.stuck.is_some() {
            return;
        }
        if let Some(d) = dir() {
            self.back_up(&d, now()).ok();
        }
    }

    pub fn back_up(&self, dir: &Path, at: i64) -> std::io::Result<PathBuf> {
        let path = dir.join(name(at));
        if !path.exists() {
            let text = self.store.export().map_err(std::io::Error::other)?;
            write(&path, &text)?;
            for old in list(dir).into_iter().skip(KEEP) {
                std::fs::remove_file(old).ok();
            }
        }
        Ok(path)
    }

    pub fn backups(&self) -> Vec<PathBuf> {
        dir().map(|d| list(&d)).unwrap_or_default()
    }

    /// Goes back to a backup, after keeping things as they are in a file of their own.
    pub fn restore(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let before = self.store.export().map_err(|e| e.to_string())?;
        write(&path.with_file_name("before-restore.json"), &before).map_err(|e| e.to_string())?;
        self.store.import(&text).map_err(|e| e.to_string())?;
        self.read_choices();
        self.refresh();
        Ok(())
    }
}

/// The day a backup is from, in words.
pub fn day(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let parts: Vec<u32> = stem.trim_start_matches("settings-").split('-').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [y, m, d] if (1..=12).contains(m) => format!("{} {d}, {y}", crate::ui::month(*m)),
        _ => stem,
    }
}
