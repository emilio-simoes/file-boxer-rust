//! What the parts of the application share: dialogs, settings, log and clipboard.

use std::{path::PathBuf, rc::Rc};

use fileboxer::{DiskPath, Error};
use fileboxer_shell::FileAssociation;
use futures_util::future::LocalBoxFuture;
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, EntityId};

use crate::{
    dialogs::{Dialog, MessageDialog, MessageKind},
    disk::DiskModel,
    errors::describe,
    log::ActivityLog,
    settings::SettingsStore,
    texts::tr,
};

/// The files that a picker shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// Virtual disks.
    Disk,
    /// Backups of virtual disks.
    Backup,
    /// Every file.
    Any,
}

/// A question about files or folders of the computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileRequest {
    /// One or more files that exist.
    Files {
        /// What to choose.
        kind: FileKind,
        /// Whether to choose more than one.
        many: bool,
    },
    /// One or more folders.
    Folders {
        /// Whether to choose more than one.
        many: bool,
    },
    /// A file to write. The picker asks whether to replace it if it exists.
    NewFile {
        /// What to choose.
        kind: FileKind,
        /// The name to start with.
        name: String,
    },
}

/// Asks the user. The logic of the application does not know how it is shown, so that tests can answer.
pub trait Dialogs {
    /// Shows a dialog until it is closed.
    fn show(&self, dialog: Dialog, cx: &mut App) -> LocalBoxFuture<'static, ()>;

    /// Asks for files or folders. Nothing is returned if the user cancels.
    fn pick(&self, title: String, request: FileRequest, cx: &mut App) -> LocalBoxFuture<'static, Vec<PathBuf>>;
}

/// What the parts of the application share.
#[derive(Clone)]
pub struct Services {
    /// Asks the user.
    pub dialogs: Rc<dyn Dialogs>,
    /// The preferences.
    pub settings: Entity<SettingsStore>,
    /// The entries that were cut or copied.
    pub clipboard: Entity<EntryClipboard>,
    /// What the application did.
    pub log: Entity<ActivityLog>,
    /// Which application opens the disks.
    pub association: Rc<dyn FileAssociation>,
}

impl Services {
    /// Creates the services.
    pub fn new(
        dialogs: Rc<dyn Dialogs>,
        settings: PathBuf,
        association: Rc<dyn FileAssociation>,
        cx: &mut App,
    ) -> Self {
        Self {
            dialogs,
            settings: cx.new(|_| SettingsStore::new(settings)),
            clipboard: cx.new(|_| EntryClipboard::default()),
            log: cx.new(|_| ActivityLog::default()),
            association,
        }
    }

    /// Shows a dialog until it is closed.
    pub async fn show(&self, dialog: impl Into<Dialog>, cx: &mut AsyncApp) {
        let dialog = dialog.into();
        cx.update(|cx| self.dialogs.show(dialog, cx)).await;
    }

    /// Shows a message until it is closed.
    pub async fn message(
        &self,
        title: impl Into<String>,
        message: impl Into<String>,
        kind: MessageKind,
        cx: &mut AsyncApp,
    ) {
        let dialog = cx.new(|_| MessageDialog::new(title, message, kind));
        self.show(dialog, cx).await;
    }

    /// Asks a question. Closing the dialog means no.
    pub async fn confirm(&self, title: impl Into<String>, question: impl Into<String>, cx: &mut AsyncApp) -> bool {
        let dialog = cx.new(|_| MessageDialog::new(title, question, MessageKind::Question));
        self.show(dialog.clone(), cx).await;
        dialog.read_with(cx, |dialog, _| dialog.is_accepted)
    }

    /// Logs and shows an error.
    pub async fn error(&self, error: &Error, cx: &mut AsyncApp) {
        self.log.update(cx, |log, cx| log.add(error, cx));
        self.message(tr("Error"), describe(error), MessageKind::Error, cx).await;
    }

    /// Asks for files or folders.
    pub async fn pick(&self, title: &str, request: FileRequest, cx: &mut AsyncApp) -> Vec<PathBuf> {
        cx.update(|cx| self.dialogs.pick(title.to_owned(), request, cx)).await
    }

    /// Asks for one file or folder.
    pub async fn pick_one(&self, title: &str, request: FileRequest, cx: &mut AsyncApp) -> Option<PathBuf> {
        self.pick(title, request, cx).await.into_iter().next()
    }
}

/// The entries that were cut or copied. They can be pasted in any open disk.
#[derive(Default)]
pub struct EntryClipboard {
    content: Option<ClipboardContent>,
}

/// Entries that were cut or copied.
#[derive(Clone)]
pub struct ClipboardContent {
    /// The disk that has them.
    pub source: Entity<DiskModel>,
    /// Where they are.
    pub paths: Vec<DiskPath>,
    /// Whether to remove them from there when they are pasted.
    pub is_cut: bool,
}

impl EntryClipboard {
    /// The entries, if there are any.
    pub fn content(&self) -> Option<&ClipboardContent> {
        self.content.as_ref()
    }

    /// Replaces the entries.
    pub fn set(&mut self, content: Option<ClipboardContent>, cx: &mut Context<Self>) {
        self.content = content;
        cx.notify();
    }

    /// Forgets the entries of a disk that is being closed.
    pub fn forget(&mut self, source: EntityId, cx: &mut Context<Self>) {
        if self.content.as_ref().is_some_and(|content| content.source.entity_id() == source) {
            self.set(None, cx);
        }
    }
}
