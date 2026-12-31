//! What the application did, for the debug window and the reports.

use std::{
    collections::VecDeque,
    fmt::Display,
    fs, io,
    path::{Path, PathBuf},
};

use fileboxer::jiff::ZonedDateTime;
use gpui_kit::{Context, SharedString};

const MAXIMUM_ENTRIES: usize = 5000;

/// The latest things that the application did.
#[derive(Default)]
pub struct ActivityLog {
    entries: VecDeque<SharedString>,
}

impl ActivityLog {
    /// The messages, the oldest first.
    pub fn entries(&self) -> &VecDeque<SharedString> {
        &self.entries
    }

    /// Adds a message.
    pub fn add(&mut self, message: impl Display, cx: &mut Context<Self>) {
        if self.entries.len() == MAXIMUM_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(format!("{}  {message}", ZonedDateTime::now().strftime("%H:%M:%S")).into());
        cx.notify();
    }

    /// Removes every message.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        cx.notify();
    }

    /// Saves the messages in a new file of a folder, and returns its path.
    ///
    /// # Errors
    /// If the file cannot be written.
    pub fn save(&self, folder: &Path) -> io::Result<PathBuf> {
        let lines: Vec<&str> = self.entries.iter().map(AsRef::as_ref).collect();
        save_report(folder, "log", &lines.join("\n"))
    }
}

/// Saves a text in a new file of a folder, and returns its path.
///
/// # Errors
/// If the file cannot be written.
pub fn save_report(folder: &Path, prefix: &str, content: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let name = format!("{prefix}-{}", ZonedDateTime::now().strftime("%Y%m%d-%H%M%S"));
    let mut path = folder.join(format!("{name}.txt"));
    let mut i = 2;
    while path.exists() {
        path = folder.join(format!("{name}-{i}.txt"));
        i += 1;
    }
    fs::write(&path, content)?;
    Ok(path)
}
