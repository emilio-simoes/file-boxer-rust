use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Component, Path, PathBuf},
};

use crate::{Error, Result, error::AtPath};

/// The file of a disk, locked while it is open: shared by readers, or exclusive to one writer.
pub(crate) struct DiskFile {
    path: PathBuf,
    file: File,
    is_read_only: bool,
}

impl DiskFile {
    pub fn open(path: &Path, read_only: bool) -> Result<Self> {
        let path = full_path(path)?;
        let file = open(&path, OpenOptions::new().read(true).write(!read_only), read_only)?;
        Ok(Self { path, file, is_read_only: read_only })
    }

    pub fn create_new(path: &Path) -> Result<Self> {
        let path = full_path(path)?;
        let file = open(&path, OpenOptions::new().read(true).write(true).create_new(true), false)?;
        Ok(Self { path, file, is_read_only: false })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_read_only(&self) -> bool {
        self.is_read_only
    }

    pub fn len(&self) -> Result<u64> {
        Ok(self.file.metadata().at(&self.path)?.len())
    }

    pub fn read(&self, mut offset: u64, mut buffer: &mut [u8]) -> Result<()> {
        while !buffer.is_empty() {
            match read_at(&self.file, buffer, offset) {
                Ok(0) => return Err(Error::Corrupted("The virtual disk file is truncated.".into())),
                Ok(count) => {
                    buffer = &mut buffer[count..];
                    offset += count as u64;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error).at(&self.path),
            }
        }
        Ok(())
    }

    pub fn write(&self, mut offset: u64, mut buffer: &[u8]) -> Result<()> {
        while !buffer.is_empty() {
            match write_at(&self.file, buffer, offset) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)).at(&self.path),
                Ok(count) => {
                    buffer = &buffer[count..];
                    offset += count as u64;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error).at(&self.path),
            }
        }
        Ok(())
    }

    pub fn set_len(&self, length: u64) -> Result<()> {
        self.file.set_len(length).at(&self.path)
    }

    /// Waits until the system confirms that everything is stored.
    pub fn flush(&self) -> Result<()> {
        self.file.sync_all().at(&self.path)
    }
}

#[cfg(unix)]
fn open(path: &Path, options: &mut OpenOptions, shared: bool) -> Result<File> {
    let file = options.open(path).at(path)?;
    if file.metadata().at(path)?.is_dir() {
        return Err(io::Error::from(io::ErrorKind::IsADirectory)).at(path);
    }
    let lock = if shared { file.try_lock_shared() } else { file.try_lock() };
    match lock {
        Err(fs::TryLockError::WouldBlock) => Err(Error::InUse(path.to_owned())),
        // Some network file systems have no locks, which is no reason to refuse the disk.
        _ => Ok(file),
    }
}

#[cfg(windows)]
fn open(path: &Path, options: &mut OpenOptions, shared: bool) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ: u32 = 1;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    match options.share_mode(if shared { FILE_SHARE_READ } else { 0 }).open(path) {
        Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Err(Error::InUse(path.to_owned())),
        result => result.at(path),
    }
}

#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buffer, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buffer, offset)
}

#[cfg(unix)]
fn write_at(file: &File, buffer: &[u8], offset: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(file, buffer, offset)
}

#[cfg(windows)]
fn write_at(file: &File, buffer: &[u8], offset: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(file, buffer, offset)
}

/// Makes a path absolute and removes its `.` and `..`, without looking at the file system.
pub(crate) fn full_path(path: &Path) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(Error::InvalidArgument("The path of a file cannot be empty.".into()));
    }

    let mut result = PathBuf::new();
    for component in std::path::absolute(path).at(path)?.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other),
        }
    }
    Ok(result)
}

/// A file beside the final one, that only gets the final name when it is complete. It is deleted if that never happens.
pub(crate) struct TemporaryFile {
    path: PathBuf,
    is_complete: bool,
}

impl TemporaryFile {
    pub fn beside(path: &Path) -> Result<Self> {
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(format!(".{:016x}.tmp", u64::from_le_bytes(super::security::random()?)));
        Ok(Self { path: path.with_file_name(name), is_complete: false })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Gives the final name to the file, which must be closed.
    pub fn move_to(mut self, path: &Path, overwrite: bool) -> Result<()> {
        if !overwrite {
            // A link fails if the file exists, but renaming would replace it.
            match fs::hard_link(&self.path, path) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(Error::HostFileExists(path.to_owned()));
                }
                // Not every file system has links.
                Err(_) if path.symlink_metadata().is_ok() => return Err(Error::HostFileExists(path.to_owned())),
                Err(_) => {}
            }
        }

        fs::rename(&self.path, path).at(path)?;
        self.is_complete = true;
        Ok(())
    }

    #[cfg(unix)]
    pub fn copy_permissions_from(&self, source: &Path) -> Result<()> {
        let permissions = fs::metadata(source).at(source)?.permissions();
        fs::set_permissions(&self.path, permissions).at(&self.path)
    }

    #[cfg(not(unix))]
    pub fn copy_permissions_from(&self, _source: &Path) -> Result<()> {
        Ok(())
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if !self.is_complete {
            // There is already a more useful error, or the file has another name too.
            let _ = fs::remove_file(&self.path);
        }
    }
}
