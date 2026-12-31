//! What the application remembers between one time and the next.
//!
//! The file has the same place and names as the one of the .NET version, so that both share the same preferences.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use directories::BaseDirs;
use gpui_kit::Context;
use serde::{Deserialize, Serialize};

use crate::texts::{Language, set_language};

/// How the list shows the entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewMode {
    /// Large icons with the name below.
    LargeIcons,
    /// Small icons with the name beside, in rows.
    SmallIcons,
    /// Small icons with the name beside, in columns.
    List,
    /// A table.
    #[default]
    Details,
    /// Large icons with the name and details beside.
    Tiles,
}

/// The preferences of the user and the state of the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    /// The language, or nothing to follow the operating system.
    pub language: Option<Language>,
    /// Whether to show hidden entries.
    pub show_hidden: bool,
    /// Whether to show the properties of a file when it is double-clicked, instead of exporting it.
    pub double_click_shows_properties: bool,
    /// Whether to show the log.
    pub debug_mode: bool,
    /// Whether to save the log when the application closes.
    pub save_log_on_exit: bool,
    /// Where logs and reports go.
    pub log_folder: PathBuf,
    /// Whether to create disks with a single form.
    pub advanced_mode: bool,
    /// Whether to offer reports of unexpected errors.
    pub offer_error_reports: bool,
    /// How the list shows the entries.
    pub view_mode: ViewMode,
    /// Whether to show the tree of folders.
    pub show_folder_tree: bool,
    /// The latest disks, the most recent first.
    pub recent_files: Vec<PathBuf>,
    /// The width of the window.
    pub window_width: f32,
    /// The height of the window.
    pub window_height: f32,
    /// Whether the window is maximised.
    pub is_window_maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            show_hidden: false,
            double_click_shows_properties: false,
            debug_mode: false,
            save_log_on_exit: false,
            log_folder: Self::default_folder().join("logs"),
            advanced_mode: false,
            offer_error_reports: true,
            view_mode: ViewMode::default(),
            show_folder_tree: true,
            recent_files: Vec::new(),
            window_width: 1000.0,
            window_height: 650.0,
            is_window_maximized: false,
        }
    }
}

impl Settings {
    /// How many files are remembered.
    pub const MAXIMUM_RECENT_FILES: usize = 9;

    /// The folder where the application keeps its files.
    pub fn default_folder() -> PathBuf {
        BaseDirs::new().map(|folders| folders.config_dir().to_owned()).unwrap_or_default().join("FileBoxer")
    }

    /// Puts a file at the top of the recent ones.
    pub fn add_recent_file(&mut self, path: &Path) {
        self.remove_recent_file(path);
        self.recent_files.insert(0, path.to_owned());
        self.recent_files.truncate(Self::MAXIMUM_RECENT_FILES);
    }

    /// Forgets a recent file.
    pub fn remove_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|file| file != path);
    }

    fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(path).ok()?).ok()
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temporary, path)
    }
}

/// Keeps the settings in a file.
pub struct SettingsStore {
    path: PathBuf,
    current: Settings,
}

impl SettingsStore {
    /// Reads the settings. A missing or damaged file gives the original ones.
    pub fn new(path: PathBuf) -> Self {
        let current = Settings::read(&path).unwrap_or_default();
        set_language(current.language);
        Self { path, current }
    }

    /// The current settings.
    pub fn current(&self) -> &Settings {
        &self.current
    }

    /// Changes the settings and saves them.
    pub fn update(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.current);
        // If they cannot be saved, they still work until the application is closed.
        let _ = self.current.write(&self.path);
        set_language(self.current.language);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_remembered() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new").join("settings.json");
        let settings =
            Settings { language: Some(Language::Portuguese), view_mode: ViewMode::Tiles, ..Settings::default() };
        settings.write(&path).unwrap();
        assert_eq!(Settings::read(&path), Some(settings));
        let text = fs::read_to_string(path).unwrap();
        assert!(text.contains(r#""Language": "pt-PT""#) && text.contains(r#""ViewMode": "Tiles""#), "{text}");
    }

    #[test]
    fn a_damaged_file_gives_the_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        for content in
            ["", "null", "[]", "{", r#"{"RecentFiles": null}"#, r#"{"LogFolder": null}"#, r#"{"ViewMode": "None"}"#]
        {
            fs::write(&path, content).unwrap();
            assert_eq!(*SettingsStore::new(path.clone()).current(), Settings::default(), "{content}");
        }
    }

    #[test]
    fn only_the_latest_files_are_remembered() {
        let mut settings = Settings::default();
        for i in 0..12 {
            settings.add_recent_file(Path::new(&format!("{i}.fbox")));
        }
        settings.add_recent_file(Path::new("5.fbox"));
        assert_eq!(settings.recent_files.len(), Settings::MAXIMUM_RECENT_FILES);
        assert_eq!(settings.recent_files[..2], [PathBuf::from("5.fbox"), PathBuf::from("11.fbox")]);
        settings.remove_recent_file(Path::new("5.fbox"));
        assert_eq!(settings.recent_files.len(), 8);
    }
}
