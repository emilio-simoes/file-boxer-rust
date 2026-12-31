use std::{cmp::Reverse, fmt};

use uuid::Uuid;

use crate::{
    ChangeKind, DiskPath, Entry, Error, IntoDiskPath, RecycledEntry, Result,
    session::{OpenDisk, Session},
    storage::security,
    tree::RecycledNode,
};

/// Keeps deleted files and directories until they are restored or permanently deleted. They still take space in the disk.
///
/// Get it with [`VirtualDisk::recycle_bin`](crate::VirtualDisk::recycle_bin).
#[derive(Clone, Copy)]
pub struct RecycleBin<'a> {
    pub(crate) session: &'a Session,
}

impl fmt::Debug for RecycleBin<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecycleBin").finish_non_exhaustive()
    }
}

impl RecycleBin<'_> {
    /// Lists the contents of the recycle bin, the most recent first.
    ///
    /// # Errors
    /// Only if the disk is no longer usable after a failure.
    pub fn list(&self) -> Result<Vec<RecycledEntry>> {
        self.session.read(|disk| {
            let mut entries: Vec<_> = disk.state()?.recycle_bin.iter().map(|item| describe(disk, item)).collect();
            entries.sort_by_key(|entry| Reverse(entry.recycled_on));
            Ok(entries)
        })
    }

    /// Sends a file or directory to the recycle bin. With `force`, read-only entries are sent too.
    ///
    /// # Errors
    /// [`Error::NotFound`] if nothing exists at the path, [`Error::ReadOnly`] if the entry or something inside it is read-only, or
    /// [`Error::InvalidOperation`] if it is the root.
    pub fn recycle(&self, path: impl IntoDiskPath, force: bool) -> Result<RecycledEntry> {
        let path = path.into_disk_path()?;
        self.session.change(|disk| {
            let node = disk.state()?.get(&path)?;
            if path.is_root() {
                return Err(Error::InvalidOperation("The root directory cannot be sent to the recycle bin.".into()));
            }
            if !force {
                node.ensure_not_read_only(&path)?;
            }

            let now = disk.now();
            let id = uuid::Builder::from_random_bytes(security::random()?).into_uuid();
            let node = disk.state_mut()?.detach(&path, now)?;
            let item = RecycledNode { id, original_path: path.clone(), recycled_on: now, node };
            let entry = describe(disk, &item);
            disk.state_mut()?.recycle_bin.push(item);
            disk.report(ChangeKind::Recycled, path, None);
            Ok(entry)
        })
    }

    /// Restores an entry to its original path. Its directory is created again if it no longer exists.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no entry with that identifier, or [`Error::AlreadyExists`] if the path is in use. In that
    /// case, the entry stays in the recycle bin.
    pub fn restore(&self, id: Uuid) -> Result<Entry> {
        self.restore_entry(id, None)
    }

    /// Restores an entry to another path, which includes its name.
    ///
    /// # Errors
    /// The same as [`restore`](Self::restore).
    pub fn restore_to(&self, id: Uuid, destination: impl IntoDiskPath) -> Result<Entry> {
        self.restore_entry(id, Some(destination.into_disk_path()?))
    }

    fn restore_entry(&self, id: Uuid, destination: Option<DiskPath>) -> Result<Entry> {
        self.session.change(|disk| {
            let index = find(disk, id)?;
            let original_path = disk.state()?.recycle_bin[index].original_path.clone();
            let path = destination.unwrap_or_else(|| original_path.clone());
            if disk.state()?.root.find(&path).is_some() {
                return Err(Error::AlreadyExists(path));
            }

            disk.ensure_directory(&path.parent())?;
            let now = disk.now();
            let state = disk.state_mut()?;
            let node = state.recycle_bin[index].node.clone();
            state.attach(&path, node, now)?;
            state.recycle_bin.remove(index);
            disk.report(ChangeKind::Restored, original_path, Some(path.clone()));
            Ok(disk.describer().entry(disk.state()?.get(&path)?, &path))
        })
    }

    /// Permanently deletes one entry of the recycle bin.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no entry with that identifier.
    pub fn delete(&self, id: Uuid) -> Result<()> {
        self.session.change(|disk| {
            let index = find(disk, id)?;
            let item = disk.state_mut()?.recycle_bin.remove(index);
            disk.report(ChangeKind::Deleted, item.original_path, None);
            Ok(())
        })
    }

    /// Permanently deletes everything in the recycle bin, and returns the number of entries.
    ///
    /// # Errors
    /// Only if the change cannot be saved.
    pub fn empty(&self) -> Result<usize> {
        self.session.change(|disk| {
            let items = std::mem::take(&mut disk.state_mut()?.recycle_bin);
            let count = items.len();
            for item in items {
                disk.report(ChangeKind::Deleted, item.original_path, None);
            }
            Ok(count)
        })
    }
}

fn find(disk: &OpenDisk, id: Uuid) -> Result<usize> {
    disk.state()?.recycle_bin.iter().position(|item| item.id == id).ok_or_else(|| Error::NotFound {
        path: DiskPath::root(),
        message: format!("There is no entry '{id}' in the recycle bin."),
    })
}

fn describe(disk: &OpenDisk, item: &RecycledNode) -> RecycledEntry {
    RecycledEntry {
        id: item.id,
        entry: disk.describer().entry(&item.node, &item.original_path),
        recycled_on: item.recycled_on,
        length: item.node.total_length(),
    }
}
