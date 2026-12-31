//! The open disks, and what can be done without one.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf, absolute},
};

use fileboxer::{BACKUP_EXTENSION, Error, Monitor, VirtualDisk, back_up, restore_backup};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, Task};

use crate::{
    commands::{AppCommand, DiskCommand},
    dialogs::{AboutDialog, MessageKind, NewDiskDialog, OptionsDialog, PasswordDialog},
    disk::{DiskModel, file_stem, open_file},
    log::ActivityLog,
    operations::Operations,
    services::{FileKind, FileRequest, Services},
    settings::{Settings, SettingsStore, ViewMode},
    texts::{Language, language, tr, tr_with},
};

/// The user wants to close the application.
#[derive(Debug)]
pub struct ExitRequested;

/// The application.
pub struct Application {
    services: Services,
    operations: Entity<Operations>,
    disks: Vec<Entity<DiskModel>>,
    active: Option<usize>,
    is_log_visible: bool,
    previous: (Settings, Language),
    requests: VecDeque<PathBuf>,
    is_opening: bool,
}

impl EventEmitter<ExitRequested> for Application {}

impl Application {
    /// Creates the application without disks.
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        let operations = cx.new(|_| Operations::new(services.clone()));
        cx.observe(&operations, |_, _, cx| cx.notify()).detach();
        cx.observe(&services.settings, Self::settings_changed).detach();
        cx.observe(&services.log, |_, _, cx| cx.notify()).detach();
        let settings = services.settings.read(cx).current().clone();
        Self {
            services,
            operations,
            disks: Vec::new(),
            active: None,
            is_log_visible: settings.debug_mode,
            previous: (settings, language()),
            requests: VecDeque::new(),
            is_opening: false,
        }
    }

    /// What the parts of the application share.
    pub fn services(&self) -> &Services {
        &self.services
    }

    /// The preferences.
    pub fn settings<'a>(&self, cx: &'a App) -> &'a Settings {
        self.services.settings.read(cx).current()
    }

    /// What the application did.
    pub fn log(&self) -> &Entity<ActivityLog> {
        &self.services.log
    }

    /// The operations with files that are not open.
    pub fn operations(&self) -> &Entity<Operations> {
        &self.operations
    }

    /// The open disks.
    pub fn disks(&self) -> &[Entity<DiskModel>] {
        &self.disks
    }

    /// The position of the visible disk.
    pub fn active(&self) -> Option<usize> {
        self.active
    }

    /// The visible disk.
    pub fn active_disk(&self) -> Option<&Entity<DiskModel>> {
        self.active.and_then(|position| self.disks.get(position))
    }

    /// Whether the log is visible.
    pub fn is_log_visible(&self) -> bool {
        self.is_log_visible
    }

    /// The title of the window.
    pub fn title(&self, cx: &App) -> String {
        self.active_disk().map_or_else(|| "FileBoxer".into(), |disk| format!("{} - FileBoxer", disk.read(cx).title()))
    }

    /// Shows one of the open disks.
    pub fn activate(&mut self, position: usize, cx: &mut Context<Self>) {
        if position < self.disks.len() {
            self.active = Some(position);
            cx.notify();
        }
    }

    // Commands

    /// Whether a command can be used now.
    pub fn can(&self, command: AppCommand) -> bool {
        match command {
            AppCommand::CloseDisk | AppCommand::CloseAll => self.active.is_some(),
            _ => true,
        }
    }

    /// Runs a command, if it can be used now.
    pub fn run(&mut self, command: AppCommand, cx: &mut Context<Self>) -> Task<()> {
        use AppCommand as C;

        if !self.can(command) {
            return Task::ready(());
        }
        let this = cx.entity();
        match command {
            C::NewDisk => return cx.spawn(async move |_, cx| Self::new_disk(&this, cx).await),
            C::OpenDisk => return cx.spawn(async move |_, cx| Self::choose_disks(&this, cx).await),
            C::CloseDisk => {
                if let Some(disk) = self.active_disk().cloned() {
                    return cx.spawn(async move |_, cx| Self::close_disk(&this, disk, cx).await);
                }
            }
            C::CloseAll => return cx.spawn(async move |_, cx| Self::close_all(&this, cx).await),
            C::Exit => cx.emit(ExitRequested),
            C::ShowLargeIcons => self.change_settings(|settings| settings.view_mode = ViewMode::LargeIcons, cx),
            C::ShowSmallIcons => self.change_settings(|settings| settings.view_mode = ViewMode::SmallIcons, cx),
            C::ShowList => self.change_settings(|settings| settings.view_mode = ViewMode::List, cx),
            C::ShowDetails => self.change_settings(|settings| settings.view_mode = ViewMode::Details, cx),
            C::ShowTiles => self.change_settings(|settings| settings.view_mode = ViewMode::Tiles, cx),
            C::ToggleFolderTree => {
                self.change_settings(|settings| settings.show_folder_tree = !settings.show_folder_tree, cx);
            }
            C::ToggleLog => {
                self.is_log_visible = !self.is_log_visible;
                cx.notify();
            }
            C::BackUpFile => return cx.spawn(async move |_, cx| Self::back_up_file(&this, cx).await),
            C::RestoreBackup => return cx.spawn(async move |_, cx| Self::restore_file(&this, cx).await),
            C::ShowOptions => {
                let dialog = OptionsDialog::new(self.settings(cx).clone(), self.services.clone());
                let (services, dialog) = (self.services.clone(), cx.new(|_| dialog));
                return cx.spawn(async move |_, cx| services.show(dialog, cx).await);
            }
            C::ShowAbout => {
                let (services, dialog) = (self.services.clone(), cx.new(|_| AboutDialog));
                return cx.spawn(async move |_, cx| services.show(dialog, cx).await);
            }
            C::SaveLog => return self.save_log(false, cx),
            C::ClearLog => self.services.log.update(cx, ActivityLog::clear),
            C::SaveAndClearLog => return self.save_log(true, cx),
            C::ToggleSaveLogOnExit => {
                self.change_settings(|settings| settings.save_log_on_exit = !settings.save_log_on_exit, cx);
            }
        }
        Task::ready(())
    }

    // Disks

    async fn new_disk(this: &Entity<Self>, cx: &mut AsyncApp) {
        let services = this.read_with(cx, |this, _| this.services.clone());
        let is_advanced = services.settings.read_with(cx, |store, _| store.current().advanced_mode);
        let dialog = cx.new(|_| NewDiskDialog::new(services.clone(), is_advanced));
        services.show(dialog.clone(), cx).await;
        if let Some(disk) = dialog.update(cx, |dialog, _| dialog.disk.take()) {
            Self::add_disk(this, disk, cx).await;
        }
    }

    async fn choose_disks(this: &Entity<Self>, cx: &mut AsyncApp) {
        let services = this.read_with(cx, |this, _| this.services.clone());
        let request = FileRequest::Files { kind: FileKind::Disk, many: true };
        for path in services.pick(tr("OpenDisk"), request, cx).await {
            Self::open(this, &path, cx).await;
        }
    }

    /// Opens disks one at a time, after those that are already waiting.
    pub fn request(&mut self, paths: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) -> Task<()> {
        self.requests.extend(paths);
        if self.is_opening {
            return Task::ready(());
        }
        self.is_opening = true;
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            while let Some(path) = this.update(cx, |this, _| this.requests.pop_front()) {
                Self::open(&this, &path, cx).await;
            }
            this.update(cx, |this, _| this.is_opening = false);
        })
    }

    /// Opens a disk, or shows it if it is already open.
    pub async fn open(this: &Entity<Self>, path: &Path, cx: &mut AsyncApp) {
        let services = this.read_with(cx, |this, _| this.services.clone());
        let path = full_path(path);
        let position = this.position(&path, cx);
        if let Some(position) = position {
            this.update(cx, |this, cx| this.activate(position, cx));
            return;
        }
        if !path.is_file() {
            this.update(cx, |this, cx| this.change_settings(|settings| settings.remove_recent_file(&path), cx));
            let message = tr_with("ErrorNotFound", &[&path.display()]);
            services.message(tr("Error"), message, MessageKind::Error, cx).await;
            return;
        }

        let disk = match VirtualDisk::read_header(&path) {
            Ok(header) if header.is_encrypted() => {
                let dialog = cx.new(|_| PasswordDialog::new(&path));
                services.show(dialog.clone(), cx).await;
                match dialog.update(cx, |dialog, _| dialog.disk.take()) {
                    Some(disk) => Ok(disk),
                    None => return,
                }
            }
            Ok(_) => {
                let path = path.clone();
                cx.background_executor().spawn(async move { open_file(&path, None) }).await
            }
            Err(error) => Err(error),
        };
        match disk {
            Ok(disk) => Self::add_disk(this, disk, cx).await,
            Err(error) => services.error(&error, cx).await,
        }
    }

    async fn add_disk(this: &Entity<Self>, disk: VirtualDisk, cx: &mut AsyncApp) {
        let services = this.read_with(cx, |this, _| this.services.clone());
        let model = disk.info().and_then(|info| {
            let model = cx.new(|cx| DiskModel::new(disk, info.location, services.clone(), cx));
            model.update(cx, DiskModel::read)?;
            Ok(model)
        });
        let model = match model {
            Ok(model) => model,
            Err(error) => return services.error(&error, cx).await,
        };
        this.update(cx, |this, cx| {
            let path = model.read(cx).path().to_owned();
            cx.observe(&model, |_, _, cx| cx.notify()).detach();
            this.disks.push(model);
            this.active = Some(this.disks.len() - 1);
            this.services.log.update(cx, |log, cx| log.add(tr_with("DiskOpened", &[&path.display()]), cx));
            this.change_settings(|settings| settings.add_recent_file(&path), cx);
            cx.notify();
        });
    }

    async fn close_disk(this: &Entity<Self>, disk: Entity<DiskModel>, cx: &mut AsyncApp) {
        let operations = disk.read_with(cx, |disk, _| disk.operations().clone());
        Operations::stop(&operations, cx).await;
        this.update(cx, |this, cx| {
            let Some(position) = this.disks.iter().position(|item| *item == disk) else {
                return;
            };
            this.disks.remove(position);
            this.active = match this.active {
                Some(active) if active > position => Some(active - 1),
                Some(active) => this.disks.len().checked_sub(1).map(|last| active.min(last)),
                None => None,
            };
            let message = tr_with("DiskClosed", &[&disk.read(cx).path().display()]);
            this.services.log.update(cx, |log, cx| log.add(message, cx));
            disk.update(cx, DiskModel::close);
            cx.notify();
        });
        // The file is free for others when the model is released, which happens at the end of an update.
        drop(disk);
        cx.update(|_| {});
    }

    /// Closes one of the disks.
    pub fn close(&mut self, position: usize, cx: &mut Context<Self>) -> Task<()> {
        let (this, disk) = (cx.entity(), self.disks.get(position).cloned());
        cx.spawn(async move |_, cx| {
            if let Some(disk) = disk {
                Self::close_disk(&this, disk, cx).await;
            }
        })
    }

    async fn close_all(this: &Entity<Self>, cx: &mut AsyncApp) {
        for disk in this.read_with(cx, |this, _| this.disks.clone()) {
            Self::close_disk(this, disk, cx).await;
        }
    }

    /// Stops the operations, closes the disks and saves what the user wants to keep.
    pub fn shut_down(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let operations = this.read_with(cx, |this, _| this.operations.clone());
            Operations::stop(&operations, cx).await;
            Self::close_all(&this, cx).await;
            this.read_with(cx, |this, cx| {
                let (settings, log) = (this.settings(cx), this.services.log.read(cx));
                if settings.debug_mode && settings.save_log_on_exit && !log.entries().is_empty() {
                    // There is nobody to tell if it fails.
                    let _ = log.save(&settings.log_folder);
                }
            });
        })
    }

    // Tools

    async fn back_up_file(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, operations) = this.read_with(cx, |this, _| (this.services.clone(), this.operations.clone()));
        let request = FileRequest::Files { kind: FileKind::Disk, many: false };
        let Some(source) = services.pick_one(tr("BackupChooseDisk"), request, cx).await else {
            return;
        };
        if let Some(position) = this.position(&source, cx) {
            let disk = this.update(cx, |this, cx| {
                this.activate(position, cx);
                this.disks[position].clone()
            });
            return disk.update(cx, |disk, cx| disk.run(DiskCommand::BackUp, cx)).await;
        }
        let request =
            FileRequest::NewFile { kind: FileKind::Backup, name: format!("{}.{BACKUP_EXTENSION}", file_stem(&source)) };
        let Some(target) = services.pick_one(tr("BackupTitle"), request, cx).await else {
            return;
        };
        let message = tr_with("BackupCreated", &[&target.display()]);
        let operation = move |monitor: &mut Monitor<'_>| back_up(&source, &target, true, monitor);
        if Operations::run(&operations, tr("BackingUp"), operation, cx).await.is_some() {
            services.message(tr("BackupTitle"), message, MessageKind::Information, cx).await;
        }
    }

    async fn restore_file(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, operations) = this.read_with(cx, |this, _| (this.services.clone(), this.operations.clone()));
        let request = FileRequest::Files { kind: FileKind::Backup, many: false };
        let Some(source) = services.pick_one(tr("RestoreChooseBackup"), request, cx).await else {
            return;
        };
        let name = format!("{}.{}", file_stem(&source), VirtualDisk::FILE_EXTENSION);
        let request = FileRequest::NewFile { kind: FileKind::Disk, name };
        let Some(target) = services.pick_one(tr("RestoreTitle"), request, cx).await else {
            return;
        };
        if this.position(&target, cx).is_some() {
            return services.message(tr("RestoreTitle"), tr("ErrorDiskIsOpen"), MessageKind::Error, cx).await;
        }
        let path = target.clone();
        let operation = move |monitor: &mut Monitor<'_>| restore_backup(&source, &target, true, monitor);
        if Operations::run(&operations, tr("Restoring"), operation, cx).await.is_some() {
            Self::open(this, &path, cx).await;
        }
    }

    fn save_log(&mut self, clear: bool, cx: &mut Context<Self>) -> Task<()> {
        let result = self.services.log.read(cx).save(&self.settings(cx).log_folder);
        match result {
            Ok(path) => {
                self.services.log.update(cx, |log, cx| {
                    if clear {
                        log.clear(cx);
                    } else {
                        log.add(tr_with("LogSaved", &[&path.display()]), cx);
                    }
                });
                Task::ready(())
            }
            Err(error) => {
                let (services, error) = (self.services.clone(), Error::from(error));
                cx.spawn(async move |_, cx| services.error(&error, cx).await)
            }
        }
    }

    // Settings

    /// Changes the preferences.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        self.services.settings.update(cx, |store, cx| store.update(change, cx));
    }

    fn settings_changed(&mut self, store: Entity<SettingsStore>, cx: &mut Context<Self>) {
        let current = (store.read(cx).current().clone(), language());
        let previous = std::mem::replace(&mut self.previous, current.clone());
        if previous.0.debug_mode != current.0.debug_mode {
            self.is_log_visible = current.0.debug_mode;
        }
        if previous.0.show_hidden != current.0.show_hidden || previous.1 != current.1 {
            for disk in &self.disks {
                disk.update(cx, DiskModel::refresh);
            }
        }
        cx.notify();
    }
}

trait ApplicationEntity {
    fn position(&self, path: &Path, cx: &AsyncApp) -> Option<usize>;
}

impl ApplicationEntity for Entity<Application> {
    fn position(&self, path: &Path, cx: &AsyncApp) -> Option<usize> {
        let path = full_path(path);
        self.read_with(cx, |this, cx| this.disks.iter().position(|disk| disk.read(cx).path() == path))
    }
}

fn full_path(path: &Path) -> PathBuf {
    absolute(path).unwrap_or_else(|_| path.to_owned())
}
