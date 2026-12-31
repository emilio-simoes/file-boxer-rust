//! Keeps the details of unexpected errors, so that the user can save a report.
//!
//! An unexpected error usually ends the application, and then the report is offered the next time that it starts.

use std::{backtrace::Backtrace, fs, panic, path::PathBuf, sync::OnceLock};

use crate::settings::Settings;

static PENDING: OnceLock<PathBuf> = OnceLock::new();

/// The details of an unexpected error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnexpectedError {
    /// What happened.
    pub message: String,
    /// What helps to find the cause.
    pub details: String,
}

/// Keeps the details of the errors from now on.
pub fn watch() {
    let _ = PENDING.set(Settings::default_folder().join("unexpected-error.txt"));
    let show = panic::take_hook();
    panic::set_hook(Box::new(move |information| {
        let details = format!(
            "FileBoxer {}\n{} {}\n{}\n{information}\n{}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            env!("FILEBOXER_COMPILER"),
            Backtrace::force_capture()
        );
        if let Some(path) = PENDING.get() {
            let _ = path.parent().map(fs::create_dir_all);
            let _ = fs::write(path, details);
        }
        show(information);
    }));
}

/// The error that was not reported yet, if there is one. It is only returned once.
pub fn take() -> Option<UnexpectedError> {
    let path = PENDING.get()?;
    let details = fs::read_to_string(path).ok()?;
    fs::remove_file(path).ok()?;
    // The message comes after the three lines of the versions and the one with the place in the code.
    let message = details.lines().nth(4).unwrap_or_default().to_owned();
    Some(UnexpectedError { message, details })
}
