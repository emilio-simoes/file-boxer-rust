use std::{
    fmt,
    io::{self, Read, Seek, SeekFrom},
    sync::Arc,
};

use jiff::Timestamp;

use crate::{
    Attributes, ChangeKind, DirectoryStatistics, DiskPath, Entry, Error, IntoDiskPath, Monitor, Result, dates,
    session::{OpenBlobGuard, OpenDisk, Session},
    storage::blob::{Blob, BlobReader},
    text::compare_names,
    tree::{Node, NodeData},
};

/// Reads and changes the files and directories of a disk. Get it with [`VirtualDisk::files`](crate::VirtualDisk::files).
///
/// Each method that changes something either completes and is saved, or fails and leaves the disk as it was. Use
/// [`VirtualDisk::begin_transaction`](crate::VirtualDisk::begin_transaction) to save many changes together.
///
/// Every method that receives a path returns [`Error::InvalidPath`] if it is not valid.
#[derive(Clone, Copy)]
pub struct Files<'a> {
    pub(crate) session: &'a Session,
}

impl fmt::Debug for Files<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Files").finish_non_exhaustive()
    }
}

impl Files<'_> {
    /// Checks whether a file or directory exists. Hidden entries count too, and a path that is not valid does not exist.
    #[must_use]
    pub fn exists(&self, path: impl IntoDiskPath) -> bool {
        self.entry(path).is_ok()
    }

    /// Checks whether there is a file at a path.
    #[must_use]
    pub fn is_file(&self, path: impl IntoDiskPath) -> bool {
        self.entry(path).is_ok_and(|entry| entry.is_file())
    }

    /// Checks whether there is a directory at a path.
    #[must_use]
    pub fn is_directory(&self, path: impl IntoDiskPath) -> bool {
        self.entry(path).is_ok_and(|entry| entry.is_directory())
    }

    /// Gets a file or directory.
    ///
    /// # Errors
    /// [`Error::NotFound`] if nothing exists at the path.
    pub fn entry(&self, path: impl IntoDiskPath) -> Result<Entry> {
        let path = path.into_disk_path()?;
        self.session.read(|disk| Ok(disk.describer().entry(disk.state()?.get(&path)?, &path)))
    }

    /// Lists a directory: first the directories, then the files, each sorted by name. Hidden entries are not included.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no directory at the path.
    pub fn list(&self, directory: impl IntoDiskPath) -> Result<Vec<Entry>> {
        self.list_entries(directory, false)
    }

    /// Lists a directory like [`list`](Self::list), including the hidden entries.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no directory at the path.
    pub fn list_all(&self, directory: impl IntoDiskPath) -> Result<Vec<Entry>> {
        self.list_entries(directory, true)
    }

    fn list_entries(&self, directory: impl IntoDiskPath, include_hidden: bool) -> Result<Vec<Entry>> {
        let path = directory.into_disk_path()?;
        self.session.read(|disk| {
            let describer = disk.describer();
            let mut entries: Vec<_> = disk
                .state()?
                .directory(&path)?
                .iter()
                .filter(|(_, child)| include_hidden || !child.attributes.hidden)
                .map(|(name, child)| describer.entry(child, &path.append(name)))
                .collect();
            entries.sort_by(|left, right| {
                left.is_file().cmp(&right.is_file()).then_with(|| compare_names(left.name(), right.name()))
            });
            Ok(entries)
        })
    }

    /// Calculates the totals of everything inside a directory, including the hidden entries.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no directory at the path.
    pub fn statistics(&self, directory: impl IntoDiskPath) -> Result<DirectoryStatistics> {
        self.statistics_with(directory, true, true)
    }

    /// Calculates the totals of a directory, with or without its subdirectories and hidden entries.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no directory at the path.
    pub fn statistics_with(
        &self,
        directory: impl IntoDiskPath,
        recursive: bool,
        include_hidden: bool,
    ) -> Result<DirectoryStatistics> {
        let path = directory.into_disk_path()?;
        self.session
            .read(|disk| Ok(disk.describer().statistics(disk.state()?.directory(&path)?, recursive, include_hidden)))
    }

    /// Creates a directory and its missing parents. If it already exists, it is returned as it is.
    ///
    /// # Errors
    /// [`Error::AlreadyExists`] if there is a file at the path, or at one of its parents.
    pub fn create_directory(&self, path: impl IntoDiskPath) -> Result<Entry> {
        let path = path.into_disk_path()?;
        self.session.change(|disk| {
            disk.ensure_directory(&path)?;
            Ok(disk.describer().entry(disk.state()?.get(&path)?, &path))
        })
    }

    /// Opens a file to read it from any position.
    ///
    /// The reader keeps showing the contents from when it was opened, even if the file is changed or deleted. The disk file stays
    /// open until the reader is dropped. Reading returns an [`Error::Corrupted`] inside the [`io::Error`] if the contents are
    /// damaged, and [`Error::from`] takes it out.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no file at the path.
    pub fn open(&self, path: impl IntoDiskPath) -> Result<FileReader> {
        let path = path.into_disk_path()?;
        self.session.read(|disk| {
            let now = disk.now();
            let node = disk.state_mut()?.get_mut(&path)?;
            let NodeData::File(blob) = &node.data else {
                return Err(Error::not_a_file(&path));
            };
            let blob = blob.clone();
            node.accessed_on = now;
            Ok(FileReader { source: blob.map(|blob| disk.open_blob(&blob)).transpose()? })
        })
    }

    /// Reads a whole file.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no file at the path, or [`Error::Corrupted`] if its contents are damaged.
    pub fn read(&self, path: impl IntoDiskPath) -> Result<Vec<u8>> {
        let mut content = Vec::new();
        self.open(path)?.read_to_end(&mut content)?;
        Ok(content)
    }

    /// Reads a whole text file. It is UTF-8, unless it starts with the mark of UTF-16. Text that is not valid gets the character
    /// `U+FFFD`.
    ///
    /// # Errors
    /// The same as [`read`](Self::read).
    pub fn read_to_string(&self, path: impl IntoDiskPath) -> Result<String> {
        let content = self.read(path)?;
        let utf16 = |bytes: &[u8], convert: fn([u8; 2]) -> u16| {
            let units: Vec<_> = bytes.as_chunks().0.iter().map(|pair| convert(*pair)).collect();
            String::from_utf16_lossy(&units)
        };
        Ok(match content.as_slice() {
            [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
            [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
            [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
            _ => String::from_utf8_lossy(&content).into_owned(),
        })
    }

    /// Creates a file with everything left in a reader. Missing directories are created.
    ///
    /// To use the contents of a file in memory, a byte slice is also a reader: `files.write("/a.txt", &b"text"[..])`.
    ///
    /// The disk is locked while the contents are read, so the reader must not use the same disk. A [`FileReader`] is fine.
    ///
    /// # Errors
    /// [`Error::AlreadyExists`] if there is something at the path, or [`Error::DiskFull`] if the contents do not fit.
    pub fn write(&self, path: impl IntoDiskPath, content: impl Read) -> Result<Entry> {
        self.write_with(path, content, false, &mut Monitor::new())
    }

    /// Creates a file, or replaces the contents of an existing one, which keeps its attributes and its creation date.
    ///
    /// # Errors
    /// [`Error::ReadOnly`] if the existing file is read-only, [`Error::AlreadyExists`] if there is a directory at the path, or
    /// [`Error::DiskFull`] if the contents do not fit.
    pub fn replace(&self, path: impl IntoDiskPath, content: impl Read) -> Result<Entry> {
        self.write_with(path, content, true, &mut Monitor::new())
    }

    /// Creates a file, or replaces it if `overwrite` is true, with a monitor that can cancel it.
    ///
    /// # Errors
    /// The same as [`write`](Self::write) and [`replace`](Self::replace), and [`Error::Cancelled`].
    pub fn write_with(
        &self,
        path: impl IntoDiskPath,
        mut content: impl Read,
        overwrite: bool,
        monitor: &mut Monitor<'_>,
    ) -> Result<Entry> {
        let path = path.into_disk_path()?;
        self.session.change(|disk| {
            disk.write_file(&path, &mut content, overwrite, &mut |_| monitor.check())?;
            Ok(disk.describer().entry(disk.state()?.get(&path)?, &path))
        })
    }

    /// Permanently deletes a file or an empty directory. See also [`RecycleBin::recycle`](crate::RecycleBin::recycle).
    ///
    /// # Errors
    /// [`Error::NotFound`] if nothing exists at the path, [`Error::ReadOnly`] if the entry is read-only, or
    /// [`Error::InvalidOperation`] if it is the root or a directory that is not empty.
    pub fn delete(&self, path: impl IntoDiskPath) -> Result<()> {
        self.delete_with(path, false, false)
    }

    /// Permanently deletes a file or directory.
    ///
    /// With `recursive`, directories are deleted with their contents. With `force`, read-only entries are deleted too.
    ///
    /// # Errors
    /// The same as [`delete`](Self::delete). If something inside a directory is read-only, nothing is deleted.
    pub fn delete_with(&self, path: impl IntoDiskPath, recursive: bool, force: bool) -> Result<()> {
        let path = path.into_disk_path()?;
        self.session.change(|disk| {
            let node = disk.state()?.get(&path)?;
            if path.is_root() {
                return Err(Error::InvalidOperation("The root directory cannot be deleted.".into()));
            }
            if !recursive && node.children().is_some_and(|children| !children.is_empty()) {
                return Err(Error::InvalidOperation(format!("The directory '{path}' is not empty.")));
            }
            if !force {
                node.ensure_not_read_only(&path)?;
            }
            let now = disk.now();
            disk.state_mut()?.detach(&path, now)?;
            disk.report(ChangeKind::Deleted, path, None);
            Ok(())
        })
    }

    /// Changes the name of a file or directory.
    ///
    /// # Errors
    /// [`Error::NotFound`] if nothing exists at the path, [`Error::AlreadyExists`] if the name is in use, or
    /// [`Error::InvalidPath`] if it is not valid.
    pub fn rename(&self, path: impl IntoDiskPath, new_name: &str) -> Result<Entry> {
        let path = path.into_disk_path()?;
        let new_name = DiskPath::normalize_name(new_name)?;
        self.session.change(|disk| {
            disk.state()?.get(&path)?;
            if path.is_root() {
                return Err(Error::InvalidOperation("The root directory cannot be renamed.".into()));
            }

            let new_path = path.parent().append(&new_name);
            if new_path != path {
                let now = disk.now();
                let state = disk.state_mut()?;
                if state.root.find(&new_path).is_some() {
                    return Err(Error::AlreadyExists(new_path));
                }
                let node = state.detach(&path, now)?;
                state.attach(&new_path, node, now)?;
                disk.report(ChangeKind::Renamed, path, Some(new_path.clone()));
            }
            Ok(disk.describer().entry(disk.state()?.get(&new_path)?, &new_path))
        })
    }

    /// Copies a file or directory.
    ///
    /// It is immediate and takes no space for contents, because the copies share them until one changes. The destination includes the
    /// name of the copy, and its directory must exist. With `overwrite`, existing files are replaced and existing directories merged.
    ///
    /// # Errors
    /// - [`Error::NotFound`] if the source, or the directory of the destination, does not exist.
    /// - [`Error::AlreadyExists`] if the destination exists and cannot be replaced.
    /// - [`Error::ReadOnly`] if a file that would be replaced is read-only.
    /// - [`Error::InvalidOperation`] if one of the paths contains the other.
    pub fn copy(&self, source: impl IntoDiskPath, destination: impl IntoDiskPath, overwrite: bool) -> Result<Entry> {
        self.relocate(source.into_disk_path()?, destination.into_disk_path()?, overwrite, false)
    }

    /// Moves a file or directory. The destination works as in [`copy`](Self::copy).
    ///
    /// # Errors
    /// The same as [`copy`](Self::copy).
    pub fn move_to(&self, source: impl IntoDiskPath, destination: impl IntoDiskPath, overwrite: bool) -> Result<Entry> {
        self.relocate(source.into_disk_path()?, destination.into_disk_path()?, overwrite, true)
    }

    fn relocate(&self, source: DiskPath, destination: DiskPath, overwrite: bool, is_move: bool) -> Result<Entry> {
        self.session.change(|disk| {
            let now = disk.now();
            let state = disk.state_mut()?;
            let node = state.get(&source)?;
            if source == destination || destination.is_descendant_of(&source) || source.is_descendant_of(&destination) {
                return Err(Error::InvalidOperation(format!(
                    "'{source}' cannot be moved or copied to '{destination}'."
                )));
            }

            let parent = destination.parent();
            if let Some(existing) = state.directory(&parent)?.get(destination.name()) {
                if !overwrite {
                    return Err(Error::AlreadyExists(destination));
                }
                ensure_can_merge(node, existing, &destination)?;
            }

            let incoming = if is_move { state.detach(&source, now)? } else { node.clone() };
            merge(state.get_mut(&parent)?, &parent, destination.name(), incoming, now)?;
            let kind = if is_move { ChangeKind::Moved } else { ChangeKind::Copied };
            disk.report(kind, source, Some(destination.clone()));
            Ok(disk.describer().entry(disk.state()?.get(&destination)?, &destination))
        })
    }

    /// Replaces the attributes of a file or directory.
    ///
    /// # Errors
    /// [`Error::NotFound`] if nothing exists at the path, or [`Error::InvalidOperation`] if it is the root.
    pub fn set_attributes(&self, path: impl IntoDiskPath, attributes: Attributes) -> Result<Entry> {
        let path = path.into_disk_path()?;
        self.session.change(|disk| {
            let node = disk.state_mut()?.get_mut(&path)?;
            if path.is_root() {
                return Err(Error::InvalidOperation("The attributes of the root directory cannot be changed.".into()));
            }
            node.attributes = attributes;
            disk.report(ChangeKind::Modified, path.clone(), None);
            Ok(disk.describer().entry(disk.state()?.get(&path)?, &path))
        })
    }

    /// Changes the dates of a file or directory. `None` keeps the current one.
    ///
    /// # Errors
    /// [`Error::NotFound`] if nothing exists at the path.
    pub fn set_dates(
        &self,
        path: impl IntoDiskPath,
        created_on: Option<Timestamp>,
        modified_on: Option<Timestamp>,
    ) -> Result<Entry> {
        let path = path.into_disk_path()?;
        self.session.change(|disk| {
            let node = disk.state_mut()?.get_mut(&path)?;
            node.created_on = created_on.map_or(node.created_on, dates::round);
            node.modified_on = modified_on.map_or(node.modified_on, dates::round);
            disk.report(ChangeKind::Modified, path.clone(), None);
            Ok(disk.describer().entry(disk.state()?.get(&path)?, &path))
        })
    }
}

/// Checks a whole merge before anything changes.
fn ensure_can_merge(source: &Node, target: &Node, path: &DiskPath) -> Result<()> {
    match (source.children(), target.children()) {
        (None, None) if target.attributes.read_only => Err(Error::ReadOnly(path.clone())),
        (None, None) => Ok(()),
        (Some(source), Some(target)) => source.iter().try_for_each(|(name, child)| {
            target.get(name).map_or(Ok(()), |conflict| ensure_can_merge(child, conflict, &path.append(name)))
        }),
        // A file cannot replace a directory, or the other way around.
        _ => Err(Error::AlreadyExists(path.clone())),
    }
}

fn merge(parent: &mut Node, parent_path: &DiskPath, name: &str, incoming: Node, now: Timestamp) -> Result<()> {
    let existing = parent.children_mut().and_then(|children| children.get_mut(name));
    match (incoming, existing) {
        (Node { data: NodeData::Directory(children), .. }, Some(existing)) if existing.children().is_some() => {
            let path = parent_path.append(name);
            children.into_iter().try_for_each(|(name, child)| merge(existing, &path, &name, child, now))
        }
        (incoming, existing) => {
            if existing.is_some() {
                parent.detach(name, now);
            }
            parent.attach(parent_path, name, incoming, now)
        }
    }
}

impl OpenDisk {
    pub(crate) fn ensure_directory(&mut self, path: &DiskPath) -> Result<()> {
        let now = self.now();
        for created in self.state_mut()?.ensure_directory(path, now)? {
            self.report(ChangeKind::Created, created, None);
        }
        Ok(())
    }

    /// Creates a file or replaces its contents. Shared by direct writes and imports.
    pub(crate) fn write_file(
        &mut self,
        path: &DiskPath,
        content: &mut dyn Read,
        overwrite: bool,
        on_block: &mut dyn FnMut(usize) -> Result<()>,
    ) -> Result<()> {
        let exists = match self.state()?.root.find(path) {
            None => false,
            Some(node) if overwrite && node.children().is_none() => {
                node.ensure_not_read_only(path)?;
                true
            }
            Some(_) => return Err(Error::AlreadyExists(path.clone())),
        };

        // The contents are stored first, so a failure here does not change the tree.
        let blob: Option<Arc<Blob>> = self.write_blob(content, on_block)?;
        let now = self.now();
        if exists {
            let node = self.state_mut()?.get_mut(path)?;
            node.data = NodeData::File(blob);
            node.modified_on = now;
            node.accessed_on = now;
            self.report(ChangeKind::Modified, path.clone(), None);
        } else {
            self.ensure_directory(&path.parent())?;
            let state = self.state_mut()?;
            let node = Node::new(NodeData::File(blob), &state.owner, now);
            state.attach(path, node, now)?;
            self.report(ChangeKind::Created, path.clone(), None);
        }
        Ok(())
    }
}

/// Reads a file of a disk, from any position. See [`Files::open`].
pub struct FileReader {
    /// The guard comes after the reader, so the file is no longer in use when its clusters are free.
    source: Option<(BlobReader, OpenBlobGuard)>,
}

impl FileReader {
    /// The length of the file, in bytes.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.source.as_ref().map_or(0, |(reader, _)| reader.len())
    }

    /// Whether the file has no contents.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.source.is_none()
    }
}

impl Read for FileReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.source.as_mut().map_or(Ok(0), |(reader, _)| reader.read(buffer))
    }
}

impl Seek for FileReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        match &mut self.source {
            Some((reader, _)) => reader.seek(position),
            None => io::empty().seek(position),
        }
    }
}

impl fmt::Debug for FileReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileReader").field("len", &self.len()).finish_non_exhaustive()
    }
}
