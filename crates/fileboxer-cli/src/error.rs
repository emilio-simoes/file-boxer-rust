use std::{error, fmt, io, process::ExitCode};

/// An error of the command line, of the library or of the terminal.
#[derive(Debug)]
pub enum Error {
    /// The arguments cannot be used together.
    Usage(String),
    /// The disk has damaged files, which were already reported.
    Damaged,
    Library(fileboxer::Error),
    Io(io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The exit codes, which are documented in `docs/cli.md`.
mod code {
    pub const ERROR: u8 = 1;
    pub const USAGE: u8 = 2;
    pub const NOT_FOUND: u8 = 3;
    pub const CONFLICT: u8 = 4;
    pub const PASSWORD: u8 = 5;
    pub const DISK_FULL: u8 = 6;
    pub const CORRUPTED: u8 = 7;
    pub const CANCELLED: u8 = 130;
}

impl Error {
    pub fn exit_code(&self) -> ExitCode {
        use fileboxer::Error as Library;
        ExitCode::from(match self {
            Self::Usage(_) | Self::Library(Library::InvalidArgument(_) | Library::InvalidPath { .. }) => code::USAGE,
            Self::Damaged => code::CORRUPTED,
            Self::Library(error) => match error {
                Library::NotFound { .. } => code::NOT_FOUND,
                Library::AlreadyExists(_) | Library::ReadOnly(_) | Library::HostFileExists(_) | Library::InUse(_) => {
                    code::CONFLICT
                }
                Library::InvalidPassword { .. } => code::PASSWORD,
                Library::DiskFull { .. } => code::DISK_FULL,
                Library::Corrupted(_) | Library::InvalidFormat(_) | Library::UnsupportedVersion(_) => code::CORRUPTED,
                Library::Cancelled => code::CANCELLED,
                Library::Io { source, .. } => of_host_error(source),
                _ => code::ERROR,
            },
            Self::Io(error) => of_host_error(error),
        })
    }
}

fn of_host_error(error: &io::Error) -> u8 {
    match error.kind() {
        io::ErrorKind::NotFound => code::NOT_FOUND,
        io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported => code::ERROR,
        _ => code::CONFLICT,
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => f.write_str(message),
            Self::Damaged => f.write_str("The disk has damaged files."),
            Self::Library(error) => error.fmt(f),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl error::Error for Error {}

impl From<fileboxer::Error> for Error {
    fn from(error: fileboxer::Error) -> Self {
        Self::Library(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
