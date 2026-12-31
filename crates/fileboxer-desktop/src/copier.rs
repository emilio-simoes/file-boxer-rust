//! Copies entries from a disk to another.

use fileboxer::{DiskPath, Entry, Error, Monitor, Progress, VirtualDisk};

/// Copies entries to a folder of another disk. If it fails, that disk does not change.
///
/// # Errors
/// If something cannot be read or written, or if it already exists and `overwrite` is not set.
pub fn copy_between_disks(
    source: &VirtualDisk,
    paths: &[DiskPath],
    target: &VirtualDisk,
    folder: &DiskPath,
    overwrite: bool,
    monitor: &mut Monitor<'_>,
) -> Result<(), Error> {
    let mut total = 0;
    for path in paths {
        total += match source.files().entry(path)?.length() {
            Some(length) => length,
            None => source.files().statistics(path)?.length,
        };
    }
    let transaction = target.begin_transaction()?;
    let mut copier = Copier { source, target, overwrite, monitor, bytes: 0, total };
    for path in paths {
        copier.copy(&source.files().entry(path)?, &folder.join(path.name())?)?;
    }
    transaction.commit()
}

struct Copier<'a, 'm> {
    source: &'a VirtualDisk,
    target: &'a VirtualDisk,
    overwrite: bool,
    monitor: &'a mut Monitor<'m>,
    bytes: u64,
    total: u64,
}

impl Copier<'_, '_> {
    fn copy(&mut self, entry: &Entry, destination: &DiskPath) -> Result<(), Error> {
        self.monitor.check()?;
        if let Some(length) = entry.length() {
            self.monitor.report(&Progress::of_bytes(entry.path.as_str(), self.bytes, self.total));
            let content = self.source.files().open(&entry.path)?;
            self.target.files().write_with(destination, content, self.overwrite, self.monitor)?;
            self.bytes += length;
        } else {
            if !self.overwrite && self.target.files().exists(destination) {
                return Err(Error::AlreadyExists(destination.clone()));
            }
            self.target.files().create_directory(destination)?;
            for child in self.source.files().list_all(&entry.path)? {
                self.copy(&child, &destination.join(child.name())?)?;
            }
        }
        self.target.files().set_dates(destination, Some(entry.created_on), Some(entry.modified_on))?;
        self.target.files().set_attributes(destination, entry.attributes)?;
        Ok(())
    }
}
