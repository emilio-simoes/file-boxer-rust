//! What the list and the tree show.

use std::collections::HashSet;

use fileboxer::{DiskPath, Entry, EntryKind, Error, RecycledEntry, VirtualDisk, jiff::Timestamp, uuid::Uuid};

use crate::{
    formatting,
    texts::{tr, tr_with},
};

/// The picture of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryIcon {
    /// The root of a disk.
    Disk,
    /// A folder.
    Folder,
    /// The recycle bin.
    RecycleBin,
    /// A file of a type without a picture.
    File,
    /// An image.
    Image,
    /// Music or another sound.
    Audio,
    /// A video.
    Video,
    /// Files inside another.
    Archive,
    /// A document or source code.
    Text,
}

const EXTENSIONS: [(EntryIcon, &str); 5] = [
    (EntryIcon::Image, "jpg jpeg png gif bmp svg webp tif tiff heic ico"),
    (EntryIcon::Audio, "mp3 flac wav ogg opus m4a wma aac"),
    (EntryIcon::Video, "mp4 mkv avi mov webm wmv mpg mpeg"),
    (EntryIcon::Archive, "zip 7z rar gz xz zst tar bz2 fbox fbak"),
    (EntryIcon::Text, "txt md log csv json xml yml yaml doc docx odt pdf rtf html cs js ts py java c cpp h sh rs toml"),
];

/// The extension of a file name, without the dot.
pub fn extension(name: &str) -> &str {
    name.rfind('.').map_or("", |dot| &name[dot + 1..])
}

/// An entry of the list: a file or folder, or something in the recycle bin.
#[derive(Clone, Debug)]
pub struct EntryItem {
    /// The entry in the disk.
    pub entry: Entry,
    /// Its identifier and date, if it is in the recycle bin.
    pub recycled: Option<(Uuid, Timestamp)>,
    /// Its size, if it has one.
    pub length: Option<u64>,
}

impl From<Entry> for EntryItem {
    fn from(entry: Entry) -> Self {
        Self { length: entry.length(), entry, recycled: None }
    }
}

impl From<RecycledEntry> for EntryItem {
    fn from(item: RecycledEntry) -> Self {
        Self { entry: item.entry, recycled: Some((item.id, item.recycled_on)), length: Some(item.length) }
    }
}

impl EntryItem {
    /// The name.
    pub fn name(&self) -> &str {
        self.entry.name()
    }

    /// Whether it is a folder that can be opened.
    pub fn is_open_folder(&self) -> bool {
        self.entry.is_directory() && self.recycled.is_none()
    }

    /// The size as text. Folders have none.
    pub fn size_text(&self) -> String {
        self.length.map(formatting::size).unwrap_or_default()
    }

    /// The type as text.
    pub fn type_text(&self) -> String {
        if self.entry.is_directory() {
            return tr("Folder").into();
        }
        match extension(self.name()) {
            "" => tr("File").into(),
            extension => tr_with("FileType", &[&extension.to_uppercase()]),
        }
    }

    /// When it was recycled, or changed.
    pub fn date(&self) -> Timestamp {
        self.recycled.map_or(self.entry.modified_on, |(_, date)| date)
    }

    /// The date as text.
    pub fn date_text(&self) -> String {
        formatting::date(self.date())
    }

    /// The type and size.
    pub fn details(&self) -> String {
        if self.entry.is_directory() { self.type_text() } else { format!("{}, {}", self.type_text(), self.size_text()) }
    }

    /// Everything that fits in a tool tip.
    pub fn tool_tip(&self) -> String {
        format!("{}\n{}\n{}", self.entry.path, self.details(), self.date_text())
    }

    /// Its picture.
    pub fn icon(&self) -> EntryIcon {
        if self.entry.is_directory() {
            return EntryIcon::Folder;
        }
        let extension = extension(self.name()).to_lowercase();
        EXTENSIONS
            .iter()
            .find(|(_, extensions)| extensions.split(' ').any(|item| item == extension))
            .map_or(EntryIcon::File, |(icon, _)| *icon)
    }
}

/// A visible folder of a tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    /// Where it is.
    pub path: DiskPath,
    /// How many folders it is inside of.
    pub depth: usize,
    /// Whether it has folders inside.
    pub has_children: bool,
    /// Whether the folders inside are visible.
    pub is_expanded: bool,
    /// Whether it is hidden.
    pub is_hidden: bool,
}

/// What a key does in a tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeStep {
    /// Selects a folder.
    Select(DiskPath),
    /// Shows or hides the folders inside another.
    Expand(DiskPath, bool),
}

/// The folders of a disk.
#[derive(Debug)]
pub struct FolderTree {
    expanded: HashSet<DiskPath>,
    rows: Vec<TreeRow>,
}

impl Default for FolderTree {
    fn default() -> Self {
        Self { expanded: HashSet::from([DiskPath::root()]), rows: Vec::new() }
    }
}

impl FolderTree {
    /// The visible folders, from top to bottom.
    pub fn rows(&self) -> &[TreeRow] {
        &self.rows
    }

    /// Reads the visible folders again.
    ///
    /// # Errors
    /// If the disk cannot be read.
    pub fn refresh(&mut self, disk: &VirtualDisk, show_hidden: bool) -> Result<(), Error> {
        self.rows.clear();
        let folders = folders(disk, &DiskPath::root(), show_hidden)?;
        self.add(disk, DiskPath::root(), 0, false, &folders, show_hidden)
    }

    /// Shows or hides the folders inside another.
    ///
    /// # Errors
    /// If the disk cannot be read.
    pub fn set_expanded(
        &mut self,
        path: &DiskPath,
        is_expanded: bool,
        disk: &VirtualDisk,
        show_hidden: bool,
    ) -> Result<(), Error> {
        let has_changed = if is_expanded { self.expanded.insert(path.clone()) } else { self.expanded.remove(path) };
        if has_changed { self.refresh(disk, show_hidden) } else { Ok(()) }
    }

    /// Makes a folder visible.
    ///
    /// # Errors
    /// If the disk cannot be read.
    pub fn reveal(&mut self, path: &DiskPath, disk: &VirtualDisk, show_hidden: bool) -> Result<(), Error> {
        let mut has_changed = false;
        let mut path = path.clone();
        while !path.is_root() {
            path = path.parent();
            has_changed |= self.expanded.insert(path.clone());
        }
        if has_changed { self.refresh(disk, show_hidden) } else { Ok(()) }
    }

    /// The position of a visible folder.
    pub fn position(&self, path: &DiskPath) -> Option<usize> {
        self.rows.iter().position(|row| row.path == *path)
    }

    /// What an arrow key does when a folder is selected.
    pub fn step(&self, selected: &DiskPath, key: &str) -> Option<TreeStep> {
        let position = self.position(selected)?;
        let row = &self.rows[position];
        let select = |position: usize| self.rows.get(position).map(|row| TreeStep::Select(row.path.clone()));
        match key {
            "up" => select(position.checked_sub(1)?),
            "down" => select(position + 1),
            "home" => select(0),
            "end" => select(self.rows.len() - 1),
            "right" if row.has_children && !row.is_expanded => Some(TreeStep::Expand(row.path.clone(), true)),
            "right" if row.has_children => select(position + 1),
            "left" if row.is_expanded => Some(TreeStep::Expand(row.path.clone(), false)),
            "left" if !row.path.is_root() => Some(TreeStep::Select(row.path.parent())),
            _ => None,
        }
    }

    fn add(
        &mut self,
        disk: &VirtualDisk,
        path: DiskPath,
        depth: usize,
        is_hidden: bool,
        children: &[Entry],
        show_hidden: bool,
    ) -> Result<(), Error> {
        let is_expanded = !children.is_empty() && self.expanded.contains(&path);
        self.rows.push(TreeRow { path, depth, has_children: !children.is_empty(), is_expanded, is_hidden });
        if is_expanded {
            for child in children {
                let grandchildren = folders(disk, &child.path, show_hidden)?;
                self.add(disk, child.path.clone(), depth + 1, child.attributes.hidden, &grandchildren, show_hidden)?;
            }
        }
        Ok(())
    }
}

fn folders(disk: &VirtualDisk, path: &DiskPath, show_hidden: bool) -> Result<Vec<Entry>, Error> {
    let mut entries = if show_hidden { disk.files().list_all(path)? } else { disk.files().list(path)? };
    entries.retain(|entry| entry.kind() == EntryKind::Directory);
    Ok(entries)
}
