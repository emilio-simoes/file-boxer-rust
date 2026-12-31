use std::path::{Path, PathBuf};

use fileboxer::{DiskPath, Error, VirtualDisk};
use gpui_kit::{Context, Task};

use super::Closed;
use crate::{
    disk::open_file,
    errors::describe,
    log::save_report,
    texts::{tr, tr_with},
    unexpected::UnexpectedError,
};

/// Presents the application.
#[derive(Default)]
pub struct AboutDialog;

/// What a message is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    /// Something that is good to know.
    Information,
    /// Something to answer with yes or no.
    Question,
    /// Something that went wrong.
    Error,
}

/// A message or a question.
pub struct MessageDialog {
    /// The title.
    pub title: String,
    /// The message.
    pub message: String,
    /// What it is about.
    pub kind: MessageKind,
    /// Whether the answer was yes.
    pub is_accepted: bool,
}

impl MessageDialog {
    /// Creates a message.
    pub fn new(title: impl Into<String>, message: impl Into<String>, kind: MessageKind) -> Self {
        Self { title: title.into(), message: message.into(), kind, is_accepted: false }
    }

    /// Answers yes.
    pub fn accept(&mut self, cx: &mut Context<Self>) {
        self.is_accepted = true;
        cx.emit(Closed);
    }
}

/// Asks for a name.
pub struct InputDialog {
    /// The title.
    pub title: String,
    /// The name.
    pub value: String,
    /// What is wrong with it.
    pub error: String,
    /// Whether the name is valid and the user accepted it.
    pub is_accepted: bool,
    is_available: Box<dyn Fn(&str) -> bool>,
}

impl InputDialog {
    /// Creates the dialog with a first name, and a function to know if a name can be used.
    pub fn new(title: &str, value: String, is_available: impl Fn(&str) -> bool + 'static) -> Self {
        Self {
            title: title.into(),
            value,
            error: String::new(),
            is_accepted: false,
            is_available: Box::new(is_available),
        }
    }

    /// Accepts the name, if it is valid.
    pub fn accept(&mut self, cx: &mut Context<Self>) {
        if !DiskPath::is_valid_name(&self.value) {
            self.error = tr("ErrorInvalidName").into();
        } else if !(self.is_available)(&self.value) {
            self.error = tr_with("ErrorAlreadyExists", &[&self.value]);
        } else {
            self.is_accepted = true;
            cx.emit(Closed);
        }
        cx.notify();
    }
}

/// Asks for the password of a disk, and opens it.
pub struct PasswordDialog {
    /// Where the disk is.
    pub path: PathBuf,
    /// The password.
    pub password: String,
    /// What went wrong.
    pub error: String,
    /// Whether the disk is being opened.
    pub is_opening: bool,
    /// The disk, when it is open.
    pub disk: Option<VirtualDisk>,
}

impl PasswordDialog {
    /// Creates the dialog for a disk.
    pub fn new(path: &Path) -> Self {
        Self { path: path.to_owned(), password: String::new(), error: String::new(), is_opening: false, disk: None }
    }

    /// The name of the file.
    pub fn disk_name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Opens the disk with the password.
    pub fn accept(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.is_opening {
            return Task::ready(());
        }
        self.is_opening = true;
        self.error.clear();
        cx.notify();
        let (path, password) = (self.path.clone(), self.password.clone());
        // Deriving the keys is slow on purpose.
        let opening = cx.background_executor().spawn(async move { open_file(&path, Some(&password)) });
        cx.spawn(async move |this, cx| {
            let result = opening.await;
            let _ = this.update(cx, |this, cx| {
                this.is_opening = false;
                match result {
                    Ok(disk) => {
                        this.disk = Some(disk);
                        cx.emit(Closed);
                    }
                    Err(error) => {
                        if matches!(error, Error::InvalidPassword { .. }) {
                            this.password.clear();
                        }
                        this.error = describe(&error);
                    }
                }
                cx.notify();
            });
        })
    }
}

/// Offers to save a report of an unexpected error.
pub struct ErrorReportDialog {
    /// What happened.
    pub report: UnexpectedError,
    /// What the user was doing.
    pub comments: String,
    /// Whether the user does not want more reports.
    pub do_not_ask_again: bool,
    /// Where the report was saved.
    pub saved_path: Option<PathBuf>,
    /// Why the report could not be saved.
    pub error: String,
    folder: PathBuf,
}

impl ErrorReportDialog {
    /// Creates the dialog for an error, with the folder for the reports.
    pub fn new(report: UnexpectedError, folder: PathBuf) -> Self {
        Self {
            report,
            comments: String::new(),
            do_not_ask_again: false,
            saved_path: None,
            error: String::new(),
            folder,
        }
    }

    /// Saves the report.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.saved_path.is_none() {
            match save_report(&self.folder, "error", &format!("{}\n{}", self.comments, self.report.details)) {
                Ok(path) => self.saved_path = Some(path),
                Err(error) => self.error = describe(&error.into()),
            }
            cx.notify();
        }
    }
}
