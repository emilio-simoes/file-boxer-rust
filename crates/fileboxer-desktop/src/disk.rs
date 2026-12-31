//! An open disk: what it shows and what can be done with it.

use std::{collections::HashSet, io::ErrorKind, path::Path, path::PathBuf, sync::Arc};

use fileboxer::{BACKUP_EXTENSION, DiskPath, EntryKind, Error, TransferOptions, VirtualDisk};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, Subscription, Task};
use icu_collator::{Collator, CollatorBorrowed, options::CollatorOptions};
use icu_locale_core::Locale;

use crate::{
    commands::DiskCommand,
    copier::copy_between_disks,
    dialogs::{Closed, DiskPropertiesDialog, EntryPropertiesDialog, InputDialog, MessageKind, SelectFolderDialog},
    entries::{EntryItem, FolderTree, extension},
    formatting::size,
    operations::Operations,
    search::SearchModel,
    selection::Selection,
    services::{ClipboardContent, FileKind, FileRequest, Services},
    texts::{language, tr, tr_with},
};

/// Where the user is in a disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    /// In a folder.
    Folder(DiskPath),
    /// In the recycle bin.
    RecycleBin,
}

/// What the entries are sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum SortColumn {
    Name,
    Size,
    Type,
    Date,
}

/// A new name that is being written in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renaming {
    /// The position of the entry.
    pub position: usize,
    /// The new name.
    pub name: String,
}

/// The selected entries must be visible.
#[derive(Debug)]
pub struct SelectionRevealed;

/// An open disk.
pub struct DiskModel {
    disk: Arc<VirtualDisk>,
    services: Services,
    operations: Entity<Operations>,
    title: String,
    path: PathBuf,
    location: Location,
    back: Vec<Location>,
    forward: Vec<Location>,
    address: String,
    tree: FolderTree,
    entries: Vec<EntryItem>,
    selection: Selection,
    sort_column: SortColumn,
    is_sort_descending: bool,
    status: String,
    space_status: String,
    renaming: Option<Renaming>,
    search: Option<(Entity<SearchModel>, Subscription)>,
}

impl EventEmitter<SelectionRevealed> for DiskModel {}

/// Opens a disk. If it cannot be changed, it is opened to read it.
pub fn open_file(path: &Path, password: Option<&str>) -> Result<VirtualDisk, Error> {
    match VirtualDisk::open(path, password) {
        Err(Error::Io { source, .. })
            if matches!(source.kind(), ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) =>
        {
            VirtualDisk::open_read_only(path, password)
        }
        result => result,
    }
}

impl DiskModel {
    /// Creates the model of a disk, without reading it yet.
    pub fn new(disk: VirtualDisk, path: PathBuf, services: Services, cx: &mut Context<Self>) -> Self {
        let operations = cx.new(|_| Operations::new(services.clone()));
        cx.observe(&operations, |_, _, cx| cx.notify()).detach();
        cx.observe(&services.clipboard, |_, _, cx| cx.notify()).detach();
        Self {
            path,
            disk: Arc::new(disk),
            services,
            operations,
            title: String::new(),
            location: Location::Folder(DiskPath::root()),
            back: Vec::new(),
            forward: Vec::new(),
            address: String::new(),
            tree: FolderTree::default(),
            entries: Vec::new(),
            selection: Selection::default(),
            sort_column: SortColumn::Name,
            is_sort_descending: false,
            status: String::new(),
            space_status: String::new(),
            renaming: None,
            search: None,
        }
    }

    /// The disk.
    pub fn disk(&self) -> &Arc<VirtualDisk> {
        &self.disk
    }

    /// The operations of the disk.
    pub fn operations(&self) -> &Entity<Operations> {
        &self.operations
    }

    /// The name that the disk has in the interface.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Where the file is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where the user is.
    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Whether the user is in the recycle bin.
    pub fn is_in_recycle_bin(&self) -> bool {
        self.location == Location::RecycleBin
    }

    /// Where the user is, as text.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The folders.
    pub fn tree(&self) -> &FolderTree {
        &self.tree
    }

    /// The entries of the list.
    pub fn entries(&self) -> &[EntryItem] {
        &self.entries
    }

    /// The selected entries.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// What the entries are sorted by, and whether from last to first.
    pub fn sorting(&self) -> (SortColumn, bool) {
        (self.sort_column, self.is_sort_descending)
    }

    /// What the status bar says about the entries.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// What the status bar says about the space.
    pub fn space_status(&self) -> &str {
        &self.space_status
    }

    /// The name that is being changed.
    pub fn renaming(&self) -> Option<&Renaming> {
        self.renaming.as_ref()
    }

    /// The search, if there is one.
    pub fn search(&self) -> Option<&Entity<SearchModel>> {
        self.search.as_ref().map(|(search, _)| search)
    }

    /// Whether hidden entries are visible.
    pub fn show_hidden(&self, cx: &App) -> bool {
        self.services.settings.read(cx).current().show_hidden
    }

    /// Whether an operation is in progress.
    pub fn is_busy(&self, cx: &App) -> bool {
        self.operations.read(cx).is_busy()
    }

    /// Lets go of what other parts of the application have of the disk.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.search = None;
        let id = cx.entity_id();
        self.services.clipboard.update(cx, |clipboard, cx| clipboard.forget(id, cx));
    }

    // Commands

    /// Whether a command can be used now.
    pub fn can(&self, command: DiskCommand, cx: &App) -> bool {
        use DiskCommand as C;

        if self.is_busy(cx) {
            return false;
        }
        let can_change = !self.disk.is_read_only();
        let is_in_folder = !self.is_in_recycle_bin();
        let has_selection = !self.selection.is_empty();
        match command {
            C::GoBack => !self.back.is_empty(),
            C::GoForward => !self.forward.is_empty(),
            C::GoUp => self.location != Location::Folder(DiskPath::root()),
            C::Refresh | C::SelectAll | C::ShowDiskProperties | C::Search | C::Verify | C::BackUp => true,
            C::Open | C::ShowProperties => has_selection,
            C::AddFiles | C::AddFolder | C::CreateFolder => can_change && is_in_folder,
            C::Export | C::Copy => has_selection && is_in_folder,
            C::Rename => can_change && is_in_folder && self.selection.len() == 1,
            C::Recycle | C::Cut | C::MoveTo | C::CopyTo => can_change && is_in_folder && has_selection,
            C::Delete => can_change && has_selection,
            C::Restore => can_change && has_selection && !is_in_folder,
            C::EmptyRecycleBin | C::Format | C::Defragment => can_change,
            C::Paste => can_change && is_in_folder && self.services.clipboard.read(cx).content().is_some(),
        }
    }

    /// Runs a command, if it can be used now.
    pub fn run(&mut self, command: DiskCommand, cx: &mut Context<Self>) -> Task<()> {
        use DiskCommand as C;

        if !self.can(command, cx) {
            return Task::ready(());
        }
        let this = cx.entity();
        match command {
            C::GoBack => {
                if let Some(location) = self.back.pop() {
                    self.forward.push(self.location.clone());
                    self.show(location, cx);
                }
            }
            C::GoForward => {
                if let Some(location) = self.forward.pop() {
                    self.back.push(self.location.clone());
                    self.show(location, cx);
                }
            }
            C::GoUp => {
                let parent = match &self.location {
                    Location::Folder(path) => path.parent(),
                    Location::RecycleBin => DiskPath::root(),
                };
                self.navigate(Location::Folder(parent), cx);
            }
            C::Refresh => self.refresh(cx),
            C::Open => {
                if let Some(position) = self.selection.first() {
                    return self.open(position, cx);
                }
            }
            C::SelectAll => {
                self.selection.set(0..self.entries.len());
                self.selection_changed(cx);
            }
            C::Rename => {
                if let Some(position) = self.selection.first() {
                    self.renaming = Some(Renaming { position, name: self.entries[position].name().to_owned() });
                    cx.notify();
                }
            }
            C::Cut | C::Copy => {
                let content =
                    ClipboardContent { source: this, paths: self.selected_paths(), is_cut: command == C::Cut };
                self.services.clipboard.update(cx, |clipboard, cx| clipboard.set(Some(content), cx));
            }
            C::Search => self.start_search(cx),
            C::ShowProperties => {
                if let Some(position) = self.selection.first() {
                    return self.show_properties(self.entries[position].clone(), cx);
                }
            }
            C::ShowDiskProperties => return cx.spawn(async move |_, cx| Self::show_disk_properties(&this, cx).await),
            C::AddFiles | C::AddFolder => {
                return cx.spawn(async move |_, cx| Self::add(&this, command == C::AddFiles, cx).await);
            }
            C::CreateFolder => return cx.spawn(async move |_, cx| Self::create_folder(&this, cx).await),
            C::Export => {
                let paths = self.selected_paths();
                return cx.spawn(async move |_, cx| Self::export(&this, paths, cx).await);
            }
            C::Recycle if self.is_in_recycle_bin() => return self.run(C::Delete, cx),
            C::Recycle => return cx.spawn(async move |_, cx| Self::recycle(&this, cx).await),
            C::Delete => return cx.spawn(async move |_, cx| Self::delete(&this, cx).await),
            C::Restore => return self.restore(cx),
            C::EmptyRecycleBin => return cx.spawn(async move |_, cx| Self::empty_recycle_bin(&this, cx).await),
            C::Paste => return cx.spawn(async move |_, cx| Self::paste(&this, cx).await),
            C::MoveTo | C::CopyTo => {
                return cx.spawn(async move |_, cx| Self::transfer_to_folder(&this, command == C::MoveTo, cx).await);
            }
            C::Format => return cx.spawn(async move |_, cx| Self::format(&this, cx).await),
            C::Defragment => return cx.spawn(async move |_, cx| Self::defragment(&this, cx).await),
            C::Verify => return cx.spawn(async move |_, cx| Self::verify(&this, cx).await),
            C::BackUp => return cx.spawn(async move |_, cx| Self::back_up(&this, cx).await),
        }
        Task::ready(())
    }

    // Navigation

    /// Goes to a place, and remembers where the user was.
    pub fn navigate(&mut self, location: Location, cx: &mut Context<Self>) {
        if location != self.location && !self.is_busy(cx) {
            self.back.push(self.location.clone());
            self.forward.clear();
            self.show(location, cx);
        }
    }

    /// Goes to the folder of an entry and selects it.
    pub fn reveal(&mut self, path: &DiskPath, cx: &mut Context<Self>) {
        self.navigate(Location::Folder(path.parent()), cx);
        self.select_paths(std::slice::from_ref(path), cx);
    }

    /// Goes to an address that the user wrote: a folder, a file or the recycle bin.
    pub fn go_to(&mut self, address: &str, cx: &mut Context<Self>) -> Task<()> {
        if self.is_busy(cx) {
            return Task::ready(());
        }
        if address.trim().to_lowercase() == tr("RecycleBin").to_lowercase() {
            self.navigate(Location::RecycleBin, cx);
            return Task::ready(());
        }
        let entry = DiskPath::parse(address).and_then(|path| self.disk.files().entry(path));
        match entry {
            Ok(entry) if entry.is_file() => self.reveal(&entry.path, cx),
            Ok(entry) => self.navigate(Location::Folder(entry.path), cx),
            Err(_) => {
                let (services, message) = (self.services.clone(), tr_with("ErrorNotFound", &[&address]));
                cx.notify();
                return cx.spawn(async move |_, cx| {
                    services.message(tr("Error"), message, MessageKind::Error, cx).await;
                });
            }
        }
        cx.notify();
        Task::ready(())
    }

    /// Shows or hides the folders inside another in the tree.
    pub fn set_expanded(&mut self, path: &DiskPath, is_expanded: bool, cx: &mut Context<Self>) {
        // While an operation runs, the disk cannot be read.
        if !self.is_busy(cx) {
            let show_hidden = self.show_hidden(cx);
            let result = self.tree.set_expanded(path, is_expanded, &self.disk, show_hidden);
            self.report(result, cx);
        }
    }

    /// Reads the disk again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.is_busy(cx) {
            let result = self.read(cx);
            self.report(result, cx);
        }
    }

    /// Reads the disk.
    ///
    /// # Errors
    /// If it cannot be read.
    pub fn read(&mut self, cx: &mut Context<Self>) -> Result<(), Error> {
        let info = self.disk.info()?;
        self.title = if info.label.is_empty() { file_stem(&self.path) } else { info.label.clone() };
        self.space_status = tr_with("SpaceStatus", &[&size(info.free_space()), &size(info.maximum_length)]);
        self.tree.refresh(&self.disk, self.show_hidden(cx))?;
        self.read_location(self.location.clone(), cx)
    }

    fn show(&mut self, location: Location, cx: &mut Context<Self>) {
        let result = self.read_location(location, cx);
        self.report(result, cx);
    }

    fn read_location(&mut self, mut location: Location, cx: &mut Context<Self>) -> Result<(), Error> {
        // Going back can lead to a folder that was deleted in the meantime.
        if let Location::Folder(path) = &mut location {
            while !self.disk.files().is_directory(&*path) {
                if path.is_root() {
                    break;
                }
                *path = path.parent();
            }
        }
        self.address = match &location {
            Location::Folder(path) => {
                self.tree.reveal(path, &self.disk, self.show_hidden(cx))?;
                path.to_string()
            }
            Location::RecycleBin => tr("RecycleBin").into(),
        };
        self.location = location;
        self.renaming = None;
        self.read_entries(cx)?;
        cx.notify();
        Ok(())
    }

    fn report(&self, result: Result<(), Error>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            let services = self.services.clone();
            cx.spawn(async move |_, cx| services.error(&error, cx).await).detach();
        }
        cx.notify();
    }

    // List

    /// Sorts by a column, or changes its direction.
    pub fn sort(&mut self, column: SortColumn, cx: &mut Context<Self>) {
        self.is_sort_descending = column == self.sort_column && !self.is_sort_descending;
        self.sort_column = column;
        let selected = self.selected_paths();
        self.sort_entries();
        self.select_paths(&selected, cx);
    }

    /// Changes the selection.
    pub fn select(&mut self, change: impl FnOnce(&mut Selection, usize), cx: &mut Context<Self>) {
        change(&mut self.selection, self.entries.len());
        self.selection_changed(cx);
    }

    fn select_paths(&mut self, paths: &[DiskPath], cx: &mut Context<Self>) {
        let wanted: HashSet<&DiskPath> = paths.iter().collect();
        let positions = self.entries.iter().enumerate().filter(|(_, item)| wanted.contains(&item.entry.path));
        self.selection.set(positions.map(|(position, _)| position));
        self.selection_changed(cx);
        cx.emit(SelectionRevealed);
    }

    fn selection_changed(&mut self, cx: &mut Context<Self>) {
        self.update_status();
        cx.notify();
    }

    fn selected(&self) -> impl Iterator<Item = &EntryItem> {
        self.selection.iter().filter_map(|position| self.entries.get(position))
    }

    /// The paths of the selected entries.
    pub fn selected_paths(&self) -> Vec<DiskPath> {
        self.selected().map(|item| item.entry.path.clone()).collect()
    }

    fn read_entries(&mut self, cx: &App) -> Result<(), Error> {
        self.entries = match &self.location {
            Location::RecycleBin => self.disk.recycle_bin().list()?.into_iter().map(EntryItem::from).collect(),
            Location::Folder(path) => {
                let files = self.disk.files();
                let entries = if self.show_hidden(cx) { files.list_all(path)? } else { files.list(path)? };
                entries.into_iter().map(EntryItem::from).collect()
            }
        };
        self.selection.clear();
        self.sort_entries();
        self.update_status();
        Ok(())
    }

    fn sort_entries(&mut self) {
        let collator = collator();
        let is_descending = self.is_sort_descending;
        let column = self.sort_column;
        self.entries.sort_by(|a, b| {
            let by_name = || collator.compare(a.name(), b.name());
            let order = match column {
                SortColumn::Name => by_name(),
                SortColumn::Size => a.length.unwrap_or_default().cmp(&b.length.unwrap_or_default()),
                SortColumn::Type => collator.compare(&a.type_text(), &b.type_text()),
                SortColumn::Date => a.date().cmp(&b.date()),
            };
            let order = if is_descending { order.reverse() } else { order };
            b.entry.is_directory().cmp(&a.entry.is_directory()).then(order).then_with(by_name)
        });
    }

    fn update_status(&mut self) {
        self.status = if self.selection.is_empty() {
            let folders = self.entries.iter().filter(|item| item.entry.is_directory()).count();
            tr_with("FolderContents", &[&(self.entries.len() - folders), &folders])
        } else {
            let length = self.selected().filter_map(|item| item.length).sum();
            tr_with("SelectionStatus", &[&self.selection.len(), &size(length)])
        };
    }

    // Entries

    /// Opens a folder, or does with a file what the user prefers.
    pub fn open(&mut self, position: usize, cx: &mut Context<Self>) -> Task<()> {
        let Some(item) = self.entries.get(position).filter(|_| !self.is_busy(cx)) else {
            return Task::ready(());
        };
        if item.is_open_folder() {
            self.navigate(Location::Folder(item.entry.path.clone()), cx);
            return Task::ready(());
        }
        let shows_properties = self.services.settings.read(cx).current().double_click_shows_properties;
        if item.recycled.is_some() || shows_properties {
            return self.show_properties(item.clone(), cx);
        }
        let (this, paths) = (cx.entity(), vec![item.entry.path.clone()]);
        cx.spawn(async move |_, cx| Self::export(&this, paths, cx).await)
    }

    async fn add(this: &Entity<Self>, are_files: bool, cx: &mut AsyncApp) {
        let (services, target) = this.read_with(cx, |this, _| (this.services.clone(), this.folder()));
        let sources = if are_files {
            services.pick(tr("AddFiles"), FileRequest::Files { kind: FileKind::Any, many: true }, cx).await
        } else {
            services.pick(tr("ImportFolder"), FileRequest::Folders { many: true }, cx).await
        };
        Self::import(this, sources, target, cx).await;
    }

    /// Adds files and folders of the computer to a folder.
    pub async fn import(this: &Entity<Self>, sources: Vec<PathBuf>, target: DiskPath, cx: &mut AsyncApp) {
        let (disk, operations, can_import) =
            this.read_with(cx, |this, cx| (this.disk.clone(), this.operations.clone(), !this.is_busy(cx)));
        if sources.is_empty() || !can_import || disk.is_read_only() {
            return;
        }
        let import = move |overwrite, monitor: &mut fileboxer::Monitor<'_>| {
            let options = TransferOptions { overwrite, ..TransferOptions::default() };
            disk.transfer().import(&sources, &target, &options, monitor).map(drop)
        };
        Operations::run_with_confirmation(&operations, tr("Importing"), import, cx).await;
        this.update(cx, Self::refresh);
    }

    async fn export(this: &Entity<Self>, paths: Vec<DiskPath>, cx: &mut AsyncApp) {
        let (services, disk, operations) = this.shared(cx);
        let Some(folder) = services.pick_one(tr("ExportTo"), FileRequest::Folders { many: false }, cx).await else {
            return;
        };
        let target = folder.clone();
        let export = move |overwrite, monitor: &mut fileboxer::Monitor<'_>| {
            let options = TransferOptions { overwrite, ..TransferOptions::default() };
            disk.transfer().export(&paths, &target, &options, monitor).map(drop)
        };
        if Operations::run_with_confirmation(&operations, tr("Exporting"), export, cx).await {
            this.set_status(tr_with("ExportedTo", &[&folder.display()]), cx);
        }
    }

    async fn create_folder(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, _) = this.shared(cx);
        let parent = this.read_with(cx, |this, _| this.folder());
        let name = free_name(&disk, &parent, tr("NewFolder"));
        let dialog = {
            let (disk, parent) = (disk.clone(), parent.clone());
            cx.new(|_| {
                InputDialog::new(tr("CreateFolder"), name, move |name| {
                    parent.join(name).is_ok_and(|path| !disk.files().exists(path))
                })
            })
        };
        services.show(dialog.clone(), cx).await;
        let Some(name) = dialog.read_with(cx, |dialog, _| dialog.is_accepted.then(|| dialog.value.clone())) else {
            return;
        };
        let result = parent.join(&name).and_then(|path| disk.files().create_directory(path));
        let path = result.as_ref().ok().map(|entry| entry.path.clone());
        if Self::finish_change(this, result.map(drop), cx).await {
            this.update(cx, |this, cx| this.select_paths(path.as_slice(), cx));
        }
    }

    /// Changes the text of the name that is being written.
    pub fn write_name(&mut self, name: String) {
        if let Some(renaming) = &mut self.renaming {
            renaming.name = name;
        }
    }

    /// Stops changing a name, and gives it to the entry if the user accepted it.
    pub fn end_rename(&mut self, accept: bool, cx: &mut Context<Self>) -> Task<()> {
        let Some(renaming) = self.renaming.take() else {
            return Task::ready(());
        };
        cx.notify();
        let name = renaming.name.trim().to_owned();
        let Some(item) = self.entries.get(renaming.position).filter(|item| accept && name != item.name()) else {
            return Task::ready(());
        };
        let result = self.disk.files().rename(&item.entry.path, &name);
        let path = result.as_ref().ok().map(|entry| entry.path.clone());
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            if Self::finish_change(&this, result.map(drop), cx).await {
                this.update(cx, |this, cx| this.select_paths(path.as_slice(), cx));
            }
        })
    }

    async fn recycle(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, operations) = this.shared(cx);
        let paths = this.read_with(cx, |this, _| this.selected_paths());
        if !services.confirm(tr("SendToRecycleBin"), tr_with("ConfirmRecycle", &[&paths.len()]), cx).await {
            return;
        }
        let recycle = move |force, monitor: &mut fileboxer::Monitor<'_>| {
            let transaction = disk.begin_transaction()?;
            for path in &paths {
                monitor.check()?;
                disk.recycle_bin().recycle(path, force)?;
            }
            transaction.commit()
        };
        Operations::run_with_confirmation(&operations, tr("SendToRecycleBin"), recycle, cx).await;
        this.update(cx, Self::refresh);
    }

    async fn delete(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, operations) = this.shared(cx);
        let items: Vec<EntryItem> = this.read_with(cx, |this, _| this.selected().cloned().collect());
        if !services.confirm(tr("Delete"), tr_with("ConfirmDelete", &[&items.len()]), cx).await {
            return;
        }
        let delete = move |force, monitor: &mut fileboxer::Monitor<'_>| {
            let transaction = disk.begin_transaction()?;
            for item in &items {
                monitor.check()?;
                match item.recycled {
                    Some((id, _)) => disk.recycle_bin().delete(id)?,
                    None => disk.files().delete_with(&item.entry.path, true, force)?,
                }
            }
            transaction.commit()
        };
        Operations::run_with_confirmation(&operations, tr("Delete"), delete, cx).await;
        this.update(cx, Self::refresh);
    }

    fn restore(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let disk = &self.disk;
        let restore = || {
            let transaction = disk.begin_transaction()?;
            for item in self.selected() {
                let path = &item.entry.path;
                let target = path.parent().join(&free_name(disk, &path.parent(), path.name()))?;
                if let Some((id, _)) = item.recycled {
                    disk.recycle_bin().restore_to(id, target)?;
                }
            }
            transaction.commit()
        };
        let (result, this) = (restore(), cx.entity());
        cx.spawn(async move |_, cx| {
            Self::finish_change(&this, result, cx).await;
        })
    }

    async fn empty_recycle_bin(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, _) = this.shared(cx);
        let count = disk.recycle_bin().list().map_or(0, |items| items.len());
        if count > 0 && services.confirm(tr("EmptyRecycleBin"), tr_with("ConfirmDelete", &[&count]), cx).await {
            let result = disk.recycle_bin().empty().map(drop);
            Self::finish_change(this, result, cx).await;
        }
    }

    async fn paste(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (clipboard, target) = this.read_with(cx, |this, _| (this.services.clipboard.clone(), this.folder()));
        let Some(content) = clipboard.read_with(cx, |clipboard, _| clipboard.content().cloned()) else {
            return;
        };
        if Self::transfer(this, &content.source, content.paths, target, content.is_cut, cx).await && content.is_cut {
            clipboard.update(cx, |clipboard, cx| clipboard.set(None, cx));
        }
    }

    async fn transfer_to_folder(this: &Entity<Self>, is_move: bool, cx: &mut AsyncApp) {
        let (services, disk, _) = this.shared(cx);
        let (paths, dialog) = this.read_with(cx, |this, cx| {
            let title = if is_move { tr("MoveTo") } else { tr("CopyTo") };
            let dialog = SelectFolderDialog::new(
                title,
                disk,
                this.title.clone(),
                this.folder(),
                this.show_hidden(cx),
                services.clone(),
            );
            (this.selected_paths(), dialog)
        });
        let dialog = match dialog {
            Ok(dialog) => cx.new(|_| dialog),
            Err(error) => return services.error(&error, cx).await,
        };
        services.show(dialog.clone(), cx).await;
        match dialog.read_with(cx, |dialog, _| dialog.is_accepted.then(|| dialog.selected.clone())) {
            Some(target) => {
                Self::transfer(this, this, paths, target, is_move, cx).await;
            }
            // A folder may have been created in the dialog.
            None => this.update(cx, Self::refresh),
        }
    }

    /// Moves or copies entries of this or another disk to a folder of this one.
    pub async fn transfer(
        this: &Entity<Self>,
        source: &Entity<Self>,
        paths: Vec<DiskPath>,
        target: DiskPath,
        is_move: bool,
        cx: &mut AsyncApp,
    ) -> bool {
        let (_, disk, operations) = this.shared(cx);
        let source_disk = source.read_with(cx, |source, _| source.disk.clone());
        let is_busy = cx.update(|cx| this.read(cx).is_busy(cx) || source.read(cx).is_busy(cx));
        if paths.is_empty() || is_busy || disk.is_read_only() || (is_move && source_disk.is_read_only()) {
            return false;
        }
        let is_same_disk = this == source;
        // Moving something to where it already is changes nothing.
        if is_move && is_same_disk && paths.iter().all(|path| path.parent() == target) {
            return true;
        }

        let transfer = move |overwrite, monitor: &mut fileboxer::Monitor<'_>| {
            if is_same_disk {
                return relocate(&disk, &paths, &target, is_move, overwrite);
            }
            copy_between_disks(&source_disk, &paths, &disk, &target, overwrite, monitor)?;
            if is_move {
                let transaction = source_disk.begin_transaction()?;
                for path in &paths {
                    source_disk.files().delete_with(path, true, true)?;
                }
                transaction.commit()?;
            }
            Ok(())
        };
        let description = if is_move { tr("Moving") } else { tr("Copying") };
        let is_done = Operations::run_with_confirmation(&operations, description, transfer, cx).await;
        this.update(cx, Self::refresh);
        if !is_same_disk {
            source.update(cx, Self::refresh);
        }
        is_done
    }

    // Dialogs

    /// Shows the properties of an entry.
    pub fn show_properties(&mut self, item: EntryItem, cx: &mut Context<Self>) -> Task<()> {
        if self.is_busy(cx) {
            return Task::ready(());
        }
        let (this, services) = (cx.entity(), self.services.clone());
        let dialog = EntryPropertiesDialog::new(self.disk.clone(), &item);
        cx.spawn(async move |_, cx| {
            let dialog = match dialog {
                Ok(dialog) => cx.new(|_| dialog),
                // The results of a search can be out of date.
                Err(error) => return services.error(&error, cx).await,
            };
            services.show(dialog.clone(), cx).await;
            if dialog.read_with(cx, |dialog, _| dialog.is_accepted) {
                this.update(cx, Self::refresh);
            }
        })
    }

    async fn show_disk_properties(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, _) = this.shared(cx);
        let dialog = match DiskPropertiesDialog::new(disk, services.clone()) {
            Ok(dialog) => cx.new(|_| dialog),
            Err(error) => return services.error(&error, cx).await,
        };
        services.show(dialog.clone(), cx).await;
        if dialog.read_with(cx, |dialog, _| dialog.is_accepted) {
            this.update(cx, Self::refresh);
        }
    }

    fn start_search(&mut self, cx: &mut Context<Self>) {
        let (disk, folder, services) = (cx.weak_entity(), self.folder(), self.services.clone());
        let search = cx.new(|_| SearchModel::new(disk, folder, services));
        let subscription = cx.subscribe(&search, |this, _, _: &Closed, cx| {
            this.search = None;
            cx.notify();
        });
        self.search = Some((search, subscription));
        cx.notify();
    }

    // Maintenance

    async fn format(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, _) = this.shared(cx);
        let question = this.read_with(cx, |this, _| tr_with("ConfirmFormat", &[&this.title]));
        if services.confirm(tr("FormatTitle"), question, cx).await {
            let result = disk.maintenance().format();
            Self::finish_change(this, result, cx).await;
        }
    }

    async fn defragment(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (_, disk, operations) = this.shared(cx);
        let defragment = move |monitor: &mut fileboxer::Monitor<'_>| {
            let before = disk.info()?.length;
            disk.maintenance().defragment(monitor)?;
            Ok((before, disk.info()?.length))
        };
        if let Some((before, after)) = Operations::run(&operations, tr("Defragmenting"), defragment, cx).await {
            this.update(cx, Self::refresh);
            this.set_status(tr_with("Defragmented", &[&size(before), &size(after)]), cx);
        }
    }

    async fn verify(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, operations) = this.shared(cx);
        let verify = move |monitor: &mut fileboxer::Monitor<'_>| disk.maintenance().verify(monitor);
        let Some(result) = Operations::run(&operations, tr("Verifying"), verify, cx).await else {
            return;
        };
        let (message, kind) = if result.is_healthy() {
            (tr_with("VerifiedHealthy", &[&result.checked_files]), MessageKind::Information)
        } else {
            let files: Vec<&str> = result.damaged_files.iter().take(20).map(DiskPath::as_str).collect();
            (tr_with("VerifiedDamaged", &[&files.join("\n")]), MessageKind::Error)
        };
        services.message(tr("VerifyTitle"), message, kind, cx).await;
    }

    async fn back_up(this: &Entity<Self>, cx: &mut AsyncApp) {
        let (services, disk, operations) = this.shared(cx);
        let name = this.read_with(cx, |this, _| format!("{}.{BACKUP_EXTENSION}", file_stem(&this.path)));
        let request = FileRequest::NewFile { kind: FileKind::Backup, name };
        let Some(path) = services.pick_one(tr("BackupTitle"), request, cx).await else {
            return;
        };
        let target = path.clone();
        // The file picker already asked whether to replace the file.
        let back_up = move |monitor: &mut fileboxer::Monitor<'_>| disk.maintenance().back_up(&target, true, monitor);
        if Operations::run(&operations, tr("BackingUp"), back_up, cx).await.is_some() {
            this.set_status(tr_with("BackupCreated", &[&path.display()]), cx);
        }
    }

    // Changes

    fn folder(&self) -> DiskPath {
        match &self.location {
            Location::Folder(path) => path.clone(),
            Location::RecycleBin => DiskPath::root(),
        }
    }

    async fn finish_change(this: &Entity<Self>, result: Result<(), Error>, cx: &mut AsyncApp) -> bool {
        this.update(cx, Self::refresh);
        let services = this.read_with(cx, |this, _| this.services.clone());
        match result {
            Ok(()) => true,
            Err(error) => {
                services.error(&error, cx).await;
                false
            }
        }
    }
}

trait DiskEntity {
    fn shared(&self, cx: &AsyncApp) -> (Services, Arc<VirtualDisk>, Entity<Operations>);
    fn set_status(&self, status: String, cx: &mut AsyncApp);
}

impl DiskEntity for Entity<DiskModel> {
    fn shared(&self, cx: &AsyncApp) -> (Services, Arc<VirtualDisk>, Entity<Operations>) {
        self.read_with(cx, |this, _| (this.services.clone(), this.disk.clone(), this.operations.clone()))
    }

    fn set_status(&self, status: String, cx: &mut AsyncApp) {
        self.update(cx, |this, cx| {
            this.status = status;
            cx.notify();
        });
    }
}

fn relocate(
    disk: &VirtualDisk,
    paths: &[DiskPath],
    target: &DiskPath,
    is_move: bool,
    overwrite: bool,
) -> Result<(), Error> {
    let transaction = disk.begin_transaction()?;
    for path in paths {
        let is_same_folder = path.parent() == *target;
        if !is_move {
            // A copy next to the original needs another name.
            let name = if is_same_folder { free_name(disk, target, path.name()) } else { path.name().to_owned() };
            disk.files().copy(path, target.join(&name)?, overwrite)?;
        } else if !is_same_folder {
            disk.files().move_to(path, target.join(path.name())?, overwrite)?;
        }
    }
    transaction.commit()
}

/// The first free name such as `name (2).txt`.
fn free_name(disk: &VirtualDisk, folder: &DiskPath, name: &str) -> String {
    let find = |name: &str| folder.join(name).ok().and_then(|path| disk.files().entry(path).ok());
    let Some(existing) = find(name) else {
        return name.to_owned();
    };
    let extension = if existing.kind() == EntryKind::Directory { "" } else { extension(name) };
    let (start, end) = if extension.is_empty() { (name, "") } else { name.split_at(name.len() - extension.len() - 1) };
    (2..)
        .map(|i| format!("{start} ({i}){end}"))
        .find(|candidate| find(candidate).is_none())
        .expect("there is always another number")
}

/// The name of a file without its extension.
pub fn file_stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn collator() -> CollatorBorrowed<'static> {
    let locale: Locale = language().code().parse().expect("the codes of the languages are valid");
    Collator::try_new(locale.into(), CollatorOptions::default()).expect("the data of the languages is included")
}
