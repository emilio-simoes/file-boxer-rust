use std::{fmt, io, path::Path, path::PathBuf};

use crate::DiskPath;

/// The result of an operation on a virtual disk.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong with a virtual disk.
///
/// The text of each error is written for the people who use the application.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The file is not a virtual disk, or not a backup of one.
    InvalidFormat(String),
    /// The file was created by a later version, or uses options that this version does not know.
    UnsupportedVersion(String),
    /// The contents are damaged, or were changed by something else.
    Corrupted(String),
    /// The disk is encrypted and the password is wrong or missing.
    InvalidPassword {
        /// Whether no password was given, which means that the application should ask for one.
        missing: bool,
        /// The explanation.
        message: String,
    },
    /// The contents do not fit in the disk.
    DiskFull {
        /// The maximum length of the disk, in bytes.
        maximum_length: u64,
    },
    /// The text is not a valid path or name.
    InvalidPath {
        /// The rejected text.
        path: String,
        /// Why it is not valid.
        reason: String,
    },
    /// The file, directory or recycled entry does not exist.
    NotFound {
        /// The path that was looked for, or the root for recycled entries.
        path: DiskPath,
        /// The explanation.
        message: String,
    },
    /// There is already an entry with that path.
    AlreadyExists(DiskPath),
    /// The entry, or something inside it, is read-only.
    ReadOnly(DiskPath),
    /// The operation does not make sense in the current state, such as deleting the root.
    InvalidOperation(String),
    /// An option or argument has a value that is not valid.
    InvalidArgument(String),
    /// A file of the computer already exists, and it was not asked to replace it.
    HostFileExists(PathBuf),
    /// The disk is open in another place, or in another program.
    InUse(PathBuf),
    /// The operation was cancelled with a [`CancellationToken`](crate::CancellationToken).
    Cancelled,
    /// The operating system could not complete an operation.
    Io {
        /// The file that caused the problem, if it is known.
        path: Option<PathBuf>,
        /// The original error.
        source: io::Error,
    },
}

impl Error {
    pub(crate) fn damaged_contents() -> Self {
        Self::Corrupted("The contents are damaged or were changed outside FileBoxer.".into())
    }

    pub(crate) fn damaged_file_system() -> Self {
        Self::Corrupted("The file system of the virtual disk is damaged.".into())
    }

    pub(crate) fn not_found(path: &DiskPath) -> Self {
        Self::NotFound { path: path.clone(), message: format!("'{path}' does not exist in the virtual disk.") }
    }

    pub(crate) fn not_a_directory(path: &DiskPath) -> Self {
        Self::NotFound { path: path.clone(), message: format!("'{path}' is not a directory.") }
    }

    pub(crate) fn not_a_file(path: &DiskPath) -> Self {
        Self::NotFound { path: path.clone(), message: format!("'{path}' is not a file.") }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(message)
            | Self::UnsupportedVersion(message)
            | Self::Corrupted(message)
            | Self::InvalidPassword { message, .. }
            | Self::NotFound { message, .. }
            | Self::InvalidOperation(message)
            | Self::InvalidArgument(message) => f.write_str(message),
            Self::DiskFull { maximum_length } => {
                write!(f, "The virtual disk is full. Its maximum size is {maximum_length} bytes.")
            }
            Self::InvalidPath { path, reason } => write!(f, "Invalid path '{path}': {reason}."),
            Self::AlreadyExists(path) => write!(f, "'{path}' already exists in the virtual disk."),
            Self::ReadOnly(path) => write!(f, "'{path}' is read-only."),
            Self::HostFileExists(path) => write!(f, "The file '{}' already exists.", path.display()),
            Self::InUse(path) => write!(f, "'{}' is being used by another program.", path.display()),
            Self::Cancelled => f.write_str("The operation was cancelled."),
            Self::Io { path: Some(path), source } if source.kind() == io::ErrorKind::NotFound => {
                write!(f, "'{}' does not exist.", path.display())
            }
            Self::Io { path: Some(path), source } => write!(f, "'{}': {source}", path.display()),
            Self::Io { path: None, source } => source.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Errors that came from this crate, such as the ones of [`FileReader`](crate::FileReader), get their original value back.
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.downcast::<Error>() {
            Ok(original) => original,
            Err(source) => Self::Io { path: None, source },
        }
    }
}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        match error {
            Error::Io { path: None, source } => source,
            other => io::Error::other(other),
        }
    }
}

/// Adds the file to the errors of the operating system, which do not say it.
pub(crate) trait AtPath<T> {
    fn at(self, path: &Path) -> Result<T>;
}

impl<T> AtPath<T> for io::Result<T> {
    fn at(self, path: &Path) -> Result<T> {
        self.map_err(|error| match Error::from(error) {
            Error::Io { path: None, source } => Error::Io { path: Some(path.to_owned()), source },
            other => other,
        })
    }
}
