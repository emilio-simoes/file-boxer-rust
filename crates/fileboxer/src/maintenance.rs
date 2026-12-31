use std::{
    collections::HashMap,
    fmt,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use crate::{
    DiskHeader, DiskPath, Error, Monitor, Result,
    error::AtPath,
    monitor::Tracker,
    session::{OpenDisk, Session},
    storage::{
        block::BLOCK_SIZE,
        file::{DiskFile, TemporaryFile, full_path},
    },
    text::to_upper_text,
};

/// The usual extension of the backup files, without the dot.
pub const BACKUP_EXTENSION: &str = "fbak";

const BACKUP_MAGIC: &[u8; 8] = b"FBOXBKUP";
const BACKUP_VERSION: u8 = 1;
const BACKUP_LEVEL: i32 = 5;
const HASH_SIZE: usize = 32;

/// The result of checking the files of a disk.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Verification {
    /// The number of files that were read, including the ones in the recycle bin.
    pub checked_files: usize,
    /// The files whose contents are damaged.
    pub damaged_files: Vec<DiskPath>,
}

impl Verification {
    /// Whether no file is damaged.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.damaged_files.is_empty()
    }
}

/// Takes care of a disk. Get it with [`VirtualDisk::maintenance`](crate::VirtualDisk::maintenance).
#[derive(Clone, Copy)]
pub struct Maintenance<'a> {
    pub(crate) session: &'a Session,
}

impl fmt::Debug for Maintenance<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Maintenance").finish_non_exhaustive()
    }
}

impl Maintenance<'_> {
    /// Writes the disk again, with each file in one piece and without unused space. If it fails, the disk does not change.
    ///
    /// It needs as much free space in the computer as the disk uses.
    ///
    /// # Errors
    /// [`Error::InvalidOperation`] if a file is being read or during a transaction, or [`Error::Cancelled`].
    pub fn defragment(&self, monitor: &mut Monitor<'_>) -> Result<()> {
        self.session.defragment(monitor)
    }

    /// Permanently deletes everything, including the recycle bin. The label and the other settings do not change.
    ///
    /// # Errors
    /// [`Error::InvalidOperation`] during a transaction.
    pub fn format(&self) -> Result<()> {
        self.session.change(OpenDisk::format)
    }

    /// Reads all the files, including the ones in the recycle bin, to check that they are not damaged.
    ///
    /// # Errors
    /// [`Error::Io`] if the disk file cannot be read, or [`Error::Cancelled`]. Damaged files are not errors, but part of the result.
    pub fn verify(&self, monitor: &mut Monitor<'_>) -> Result<Verification> {
        self.session.read(|disk| {
            let mut files = Vec::new();
            let mut add = |path: &DiskPath, node: &crate::tree::Node| {
                if node.children().is_none() {
                    files.push((path.clone(), node.blob().cloned()));
                }
            };
            let state = disk.state()?;
            state.root.visit(&DiskPath::root(), &mut add);
            for item in &state.recycle_bin {
                item.node.visit(&item.original_path, &mut add);
            }

            let total = files.iter().filter_map(|(_, blob)| blob.as_ref()).map(|blob| blob.length).sum();
            let mut tracker = Tracker::new(monitor, files.len(), total);
            let mut result = Verification { checked_files: files.len(), damaged_files: Vec::new() };
            // Copies share their contents, which are only read once.
            let mut checked = HashMap::new();
            let mut buffer = vec![0; BLOCK_SIZE];
            for (path, blob) in files {
                tracker.start(path.as_str());
                if let Some(blob) = blob {
                    let is_healthy = match checked.get(&blob.salt) {
                        Some(is_healthy) => {
                            tracker.advance(blob.length);
                            *is_healthy
                        }
                        None => {
                            let (mut reader, _guard) = disk.open_blob(&blob)?;
                            let is_healthy = is_healthy(&mut reader, &mut buffer, &mut tracker)?;
                            checked.insert(blob.salt, is_healthy);
                            is_healthy
                        }
                    };
                    if !is_healthy {
                        result.damaged_files.push(path);
                    }
                }
                tracker.complete();
            }
            Ok(result)
        })
    }

    /// Saves a compressed copy of the disk. An encrypted disk stays encrypted in its backup.
    ///
    /// # Errors
    /// [`Error::HostFileExists`] if the file exists and `overwrite` is false, or [`Error::Cancelled`].
    pub fn back_up(&self, destination: impl AsRef<Path>, overwrite: bool, monitor: &mut Monitor<'_>) -> Result<()> {
        self.session.read(|disk| write_backup(disk.file()?, destination.as_ref(), overwrite, monitor))
    }
}

fn is_healthy(reader: &mut impl Read, buffer: &mut [u8], tracker: &mut Tracker<'_, '_>) -> Result<bool> {
    loop {
        tracker.check()?;
        match reader.read(buffer).map_err(Error::from) {
            Ok(0) => return Ok(true),
            Ok(count) => tracker.advance(count as u64),
            Err(Error::Corrupted(_)) => return Ok(false),
            Err(error) => return Err(error),
        }
    }
}

/// Saves a compressed copy of a disk that is not open. It does not need the password.
///
/// # Errors
/// [`Error::InvalidFormat`] if the file is not a disk, [`Error::InUse`] if it is open to be changed, [`Error::HostFileExists`] if the
/// backup exists and `overwrite` is false, or [`Error::Cancelled`].
pub fn back_up(
    disk: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    overwrite: bool,
    monitor: &mut Monitor<'_>,
) -> Result<()> {
    let file = DiskFile::open(disk.as_ref(), true)?;
    DiskHeader::read(&file)?;
    write_backup(&file, destination.as_ref(), overwrite, monitor)
}

/// Creates a disk from a backup, and checks that it is exactly what was saved.
///
/// # Errors
/// [`Error::InvalidFormat`] if the file is not a backup, [`Error::Corrupted`] if it is damaged, [`Error::HostFileExists`] if the disk
/// exists and `overwrite` is false, or [`Error::Cancelled`].
pub fn restore_backup(
    backup: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    overwrite: bool,
    monitor: &mut Monitor<'_>,
) -> Result<()> {
    let backup = backup.as_ref();
    let destination = backup_destination(destination.as_ref(), overwrite)?;
    let mut input = std::fs::File::open(backup).at(backup)?;
    let damaged = || Error::Corrupted(format!("The backup '{}' is damaged.", backup.display()));

    let mut header = [0; BACKUP_MAGIC.len() + 1 + 8];
    if input.read_exact(&mut header).is_err() || !header.starts_with(BACKUP_MAGIC) {
        return Err(Error::InvalidFormat(format!("'{}' is not a virtual disk backup.", backup.display())));
    }
    let version = header[BACKUP_MAGIC.len()];
    if version != BACKUP_VERSION {
        return Err(Error::UnsupportedVersion(format!("Version {version} of the backup format is not supported.")));
    }
    let length = i64::from_le_bytes(crate::storage::array(&header, BACKUP_MAGIC.len() + 1));
    let length = u64::try_from(length).map_err(|_| damaged())?;

    let temporary = TemporaryFile::beside(&destination)?;
    let mut output =
        std::fs::OpenOptions::new().write(true).create_new(true).open(temporary.path()).at(&destination)?;
    let mut decoder = zstd::stream::read::Decoder::new(input).at(backup)?;
    let mut read = |buffer: &mut [u8]| decoder.read_exact(buffer).map_err(|_| damaged());
    let mut write = |buffer: &[u8]| output.write_all(buffer).at(&destination);
    let hash = copy(&mut read, &mut write, length, backup, monitor)?;
    let mut expected = [0; HASH_SIZE];
    read(&mut expected)?;
    if hash != expected {
        return Err(damaged());
    }

    output.sync_all().at(&destination)?;
    drop(output);
    DiskHeader::read(&DiskFile::open(temporary.path(), true)?)?;
    temporary.move_to(&destination, overwrite)
}

fn write_backup(disk: &DiskFile, destination: &Path, overwrite: bool, monitor: &mut Monitor<'_>) -> Result<()> {
    let destination = backup_destination(destination, overwrite)?;
    let is_same =
        |left: &Path, right: &Path| to_upper_text(&left.to_string_lossy()) == to_upper_text(&right.to_string_lossy());
    if is_same(&destination, disk.path()) {
        return Err(Error::InvalidOperation("A virtual disk cannot be backed up to itself.".into()));
    }

    let length = disk.len()?;
    let temporary = TemporaryFile::beside(&destination)?;
    let mut output =
        std::fs::OpenOptions::new().write(true).create_new(true).open(temporary.path()).at(&destination)?;
    let mut header = BACKUP_MAGIC.to_vec();
    header.push(BACKUP_VERSION);
    header.extend_from_slice(&length.to_le_bytes());
    output.write_all(&header).at(&destination)?;

    let mut encoder = zstd::stream::write::Encoder::new(output, BACKUP_LEVEL).at(&destination)?;
    let mut offset = 0;
    let mut read = |buffer: &mut [u8]| {
        disk.read(offset, buffer)?;
        offset += buffer.len() as u64;
        Ok(())
    };
    let hash = copy(&mut read, &mut |buffer| encoder.write_all(buffer).at(&destination), length, disk.path(), monitor)?;
    encoder.write_all(&hash).at(&destination)?;
    let output = encoder.finish().at(&destination)?;
    output.sync_all().at(&destination)?;
    drop(output);
    temporary.move_to(&destination, overwrite)
}

fn backup_destination(path: &Path, overwrite: bool) -> Result<PathBuf> {
    let path = full_path(path)?;
    if !overwrite && path.try_exists().at(&path)? {
        return Err(Error::HostFileExists(path));
    }
    Ok(path)
}

/// Copies a number of bytes and returns their SHA-256.
fn copy(
    read: &mut dyn FnMut(&mut [u8]) -> Result<()>,
    write: &mut dyn FnMut(&[u8]) -> Result<()>,
    length: u64,
    name: &Path,
    monitor: &mut Monitor<'_>,
) -> Result<[u8; HASH_SIZE]> {
    let mut hash = Sha256::new();
    let mut tracker = Tracker::new(monitor, 1, length);
    tracker.start(name.to_string_lossy());
    let mut buffer = vec![0; BLOCK_SIZE];
    let mut remaining = length;
    while remaining > 0 {
        tracker.check()?;
        let count = usize::try_from(remaining).map_or(buffer.len(), |remaining| remaining.min(buffer.len()));
        let part = &mut buffer[..count];
        read(part)?;
        hash.update(&*part);
        write(part)?;
        tracker.advance(count as u64);
        remaining -= count as u64;
    }
    tracker.complete();
    Ok(hash.finalize().into())
}
