//! The menus of the application.

use std::path::PathBuf;

use gpui_kit::{Action, App, Menu, MenuItem, SharedString};

use crate::{
    application::Application,
    commands::{ActivateDisk, AppCommand, DiskCommand, OpenRecent},
    settings::ViewMode,
    texts::{Language, language, tr},
};

/// What the menus show. They are created again only when it changes.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct MenuState {
    language: Language,
    commands: Vec<bool>,
    has_disk: bool,
    view_mode: ViewMode,
    shows_tree: bool,
    shows_log: bool,
    debug_mode: bool,
    save_log_on_exit: bool,
    recent_files: Vec<PathBuf>,
    disks: Vec<PathBuf>,
}

impl MenuState {
    /// What the menus must show now.
    pub fn new(application: &Application, cx: &App) -> Self {
        let settings = application.settings(cx);
        let disk = application.active_disk().map(|disk| disk.read(cx));
        Self {
            language: language(),
            commands: DiskCommand::ALL.iter().map(|command| disk.is_some_and(|disk| disk.can(*command, cx))).collect(),
            has_disk: disk.is_some(),
            view_mode: settings.view_mode,
            shows_tree: settings.show_folder_tree,
            shows_log: application.is_log_visible(),
            debug_mode: settings.debug_mode,
            save_log_on_exit: settings.save_log_on_exit,
            recent_files: settings.recent_files.clone(),
            disks: application.disks().iter().map(|disk| disk.read(cx).path().to_owned()).collect(),
        }
    }

    fn disk(&self, key: &'static str, command: DiskCommand) -> MenuItem {
        let position = DiskCommand::ALL.iter().position(|item| *item == command);
        let is_enabled = position.is_some_and(|position| self.commands[position]);
        item(tr(key), command.action()).disabled(!is_enabled)
    }

    /// The position of the menu that Alt and a letter open.
    pub fn position_of(&self, letter: &str) -> Option<usize> {
        // The letters are in the order of the menus, and the sixth menu is only there in debug mode.
        const DEBUG: usize = 5;
        let position = tr("MenuLetters").chars().position(|item| letter.eq_ignore_ascii_case(&item.to_string()))?;
        match position {
            DEBUG if !self.debug_mode => None,
            position if position > DEBUG && !self.debug_mode => Some(position - 1),
            position => Some(position),
        }
        .filter(|position| self.menus().get(*position).is_some_and(|menu| !menu.disabled))
    }

    /// Creates the menus.
    pub fn menus(&self) -> Vec<Menu> {
        use AppCommand as A;
        use DiskCommand as D;

        let app = |key: &'static str, command: AppCommand| item(tr(key), command.action());
        let view = |key, command, mode| app(key, command).checked(self.view_mode == mode);
        let separator = MenuItem::separator;
        let recent =
            self.recent_files.iter().map(|path| item(path.display().to_string(), Box::new(OpenRecent(path.clone()))));
        let disks = (0..)
            .zip(&self.disks)
            .map(|(position, path)| item(path.display().to_string(), Box::new(ActivateDisk(position))));

        let mut menus = Vec::new();
        // On macOS the first menu is the one of the application.
        if cfg!(target_os = "macos") {
            menus.push(Menu::new("FileBoxer").items([
                app("MenuAbout", A::ShowAbout),
                separator(),
                app("MenuOptions", A::ShowOptions),
                separator(),
                app("MenuExit", A::Exit),
            ]));
        }
        menus.push(Menu::new(tr("MenuFile")).items([
            app("MenuNew", A::NewDisk),
            app("MenuOpen", A::OpenDisk),
            app("MenuClose", A::CloseDisk).disabled(!self.has_disk),
            separator(),
            MenuItem::submenu(Menu::new(tr("MenuRecent")).items(recent).disabled(self.recent_files.is_empty())),
            self.disk("MenuDiskProperties", D::ShowDiskProperties),
            separator(),
            app("MenuExit", A::Exit),
        ]));
        menus.push(
            Menu::new(tr("MenuEdit"))
                .items([
                    self.disk("Cut", D::Cut),
                    self.disk("Copy", D::Copy),
                    self.disk("Paste", D::Paste),
                    separator(),
                    self.disk("SelectAll", D::SelectAll),
                    self.disk("SearchMenu", D::Search),
                ])
                .disabled(!self.has_disk),
        );
        let mut views = vec![
            view("LargeIcons", A::ShowLargeIcons, ViewMode::LargeIcons),
            view("SmallIcons", A::ShowSmallIcons, ViewMode::SmallIcons),
            view("ListView", A::ShowList, ViewMode::List),
            view("DetailsView", A::ShowDetails, ViewMode::Details),
            view("Tiles", A::ShowTiles, ViewMode::Tiles),
            separator(),
            app("FolderTree", A::ToggleFolderTree).checked(self.shows_tree),
        ];
        if self.debug_mode {
            views.push(app("DebugWindow", A::ToggleLog).checked(self.shows_log));
        }
        menus.push(Menu::new(tr("MenuView")).items(views));
        menus.push(
            Menu::new(tr("MenuDisk"))
                .items([
                    self.disk("MenuAddFiles", D::AddFiles),
                    self.disk("MenuCreateFolder", D::CreateFolder),
                    separator(),
                    self.disk("MenuImport", D::AddFolder),
                    self.disk("MenuExport", D::Export),
                    separator(),
                    self.disk("Rename", D::Rename),
                    self.disk("SendToRecycleBin", D::Recycle),
                    self.disk("Delete", D::Delete),
                    self.disk("EmptyRecycleBin", D::EmptyRecycleBin),
                    separator(),
                    self.disk("MoveTo", D::MoveTo),
                    self.disk("CopyTo", D::CopyTo),
                    separator(),
                    self.disk("Properties", D::ShowProperties),
                ])
                .disabled(!self.has_disk),
        );
        menus.push(Menu::new(tr("MenuTools")).items([
            self.disk("MenuFormat", D::Format),
            self.disk("MenuDefragment", D::Defragment),
            self.disk("MenuVerify", D::Verify),
            separator(),
            app("MenuBackup", A::BackUpFile),
            self.disk("MenuBackupThis", D::BackUp),
            app("MenuRestore", A::RestoreBackup),
            separator(),
            app("MenuOptions", A::ShowOptions),
        ]));
        if self.debug_mode {
            menus.push(Menu::new(tr("MenuDebug")).items([
                app("SaveLog", A::SaveLog),
                app("ClearLog", A::ClearLog),
                app("SaveAndClearLog", A::SaveAndClearLog),
                separator(),
                app("SaveLogOnExit", A::ToggleSaveLogOnExit).checked(self.save_log_on_exit),
            ]));
        }
        menus.push(
            Menu::new(tr("MenuWindow"))
                .items([
                    app("CloseAll", A::CloseAll).disabled(!self.has_disk),
                    MenuItem::submenu(Menu::new(tr("OpenDisks")).items(disks).disabled(!self.has_disk)),
                ])
                .disabled(!self.has_disk),
        );
        menus.push(Menu::new(tr("MenuHelp")).items([app("MenuAbout", A::ShowAbout)]));
        menus
    }
}

fn item(name: impl Into<SharedString>, action: Box<dyn Action>) -> MenuItem {
    MenuItem::Action { name: name.into(), action, os_action: None, checked: false, disabled: false }
}
