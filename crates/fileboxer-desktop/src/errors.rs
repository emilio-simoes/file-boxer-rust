//! What to tell the user about an error.

use std::io::ErrorKind;

use fileboxer::Error;

use crate::texts::{tr, tr_with};

/// Describes an error in the current language.
pub fn describe(error: &Error) -> String {
    match error {
        Error::InvalidPassword { missing: true, .. } => tr("ErrorPasswordMissing").into(),
        Error::InvalidPassword { .. } => tr("ErrorPasswordWrong").into(),
        Error::DiskFull { .. } => tr("ErrorDiskFull").into(),
        Error::AlreadyExists(path) => tr_with("ErrorAlreadyExists", &[path]),
        Error::HostFileExists(path) => tr_with("ErrorAlreadyExists", &[&path.display()]),
        Error::NotFound { path, .. } => tr_with("ErrorNotFound", &[path]),
        Error::ReadOnly(path) => tr_with("ErrorReadOnly", &[path]),
        Error::InvalidPath { .. } => tr("ErrorInvalidName").into(),
        Error::InvalidFormat(_) => tr("ErrorNotADisk").into(),
        Error::UnsupportedVersion(_) => tr("ErrorUnsupportedVersion").into(),
        Error::Corrupted(_) => tr("ErrorDamaged").into(),
        Error::InvalidOperation(_) => tr("ErrorInvalidOperation").into(),
        Error::Io { path: Some(path), source } if source.kind() == ErrorKind::NotFound => {
            tr_with("ErrorNotFound", &[&path.display()])
        }
        Error::Io { source, .. } if source.kind() == ErrorKind::PermissionDenied => tr("ErrorAccessDenied").into(),
        _ => tr_with("ErrorOther", &[error]),
    }
}
