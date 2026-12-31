//! How the dialogs look.

mod disk_properties;
mod entry_properties;
mod new_disk;
mod options;
mod select_folder;
mod simple;

use std::{cell::Cell, path::PathBuf, rc::Rc};

use fileboxer::{BACKUP_EXTENSION, VirtualDisk};
use futures_channel::oneshot;
use futures_util::future::LocalBoxFuture;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, ParentElement as _, Pixels,
    Render, SharedString, Window, component::WindowExt as _,
};
use rfd::AsyncFileDialog;

use crate::{
    dialogs::{Closed, Dialog},
    services::{Dialogs, FileKind, FileRequest},
    texts::tr,
};

/// The contents of a dialog.
trait DialogView: Render + Sized {
    /// What the dialog knows and does.
    type Model: EventEmitter<Closed>;

    /// How wide it is.
    const WIDTH: Pixels;

    /// Creates the contents.
    fn new(model: Entity<Self::Model>, window: &mut Window, cx: &mut Context<Self>) -> Self;

    /// The title.
    fn title(&self, cx: &App) -> SharedString;

    /// What the Enter key does.
    fn accept(&mut self, cx: &mut Context<Self>);

    /// What has the keyboard first, if it is not the first control.
    fn first_focus(&self) -> Option<&FocusHandle> {
        None
    }
}

/// Shows the dialogs inside a window.
#[derive(Default)]
pub struct WindowDialogs {
    window: Cell<Option<AnyWindowHandle>>,
}

impl WindowDialogs {
    /// Sets the window that shows the dialogs.
    pub fn attach(&self, window: AnyWindowHandle) {
        self.window.set(Some(window));
    }
}

impl Dialogs for Rc<WindowDialogs> {
    fn show(&self, dialog: Dialog, cx: &mut App) -> LocalBoxFuture<'static, ()> {
        let (sender, receiver) = oneshot::channel();
        if let Some(window) = self.window.get() {
            // If the window does not exist any more, the sender is dropped and nobody waits.
            let _ = window.update(cx, |_, window, cx| show(dialog, sender, window, cx));
        }
        Box::pin(async move {
            let _ = receiver.await;
        })
    }

    fn pick(&self, title: String, request: FileRequest, cx: &mut App) -> LocalBoxFuture<'static, Vec<PathBuf>> {
        let mut picker = AsyncFileDialog::new().set_title(title);
        if let Some(window) = self.window.get()
            && let Ok(parented) = window.update(cx, |_, window, _| picker.clone().set_parent(window))
        {
            picker = parented;
        }
        Box::pin(async move {
            let files = match request {
                FileRequest::Files { kind, many: true } => filter(picker, kind).pick_files().await,
                FileRequest::Files { kind, many: false } => {
                    filter(picker, kind).pick_file().await.map(|file| vec![file])
                }
                FileRequest::Folders { many: true } => picker.pick_folders().await,
                FileRequest::Folders { many: false } => picker.pick_folder().await.map(|folder| vec![folder]),
                FileRequest::NewFile { kind, name } => {
                    filter(picker, kind).set_file_name(name).save_file().await.map(|file| vec![file])
                }
            };
            files.unwrap_or_default().into_iter().map(|file| file.path().to_owned()).collect()
        })
    }
}

fn filter(picker: AsyncFileDialog, kind: FileKind) -> AsyncFileDialog {
    let picker = match kind {
        FileKind::Disk => picker.add_filter(tr("DiskFiles"), &[VirtualDisk::FILE_EXTENSION]),
        FileKind::Backup => picker.add_filter(tr("BackupFiles"), &[BACKUP_EXTENSION]),
        FileKind::Any => return picker,
    };
    picker.add_filter(tr("AllFiles"), &["*"])
}

/// Shows a dialog in a window. The sender is used when it closes.
fn show(dialog: Dialog, done: oneshot::Sender<()>, window: &mut Window, cx: &mut App) {
    match dialog {
        Dialog::About(model) => open::<simple::AboutView>(model, done, window, cx),
        Dialog::ChangePassword(model) => open::<disk_properties::ChangePasswordView>(model, done, window, cx),
        Dialog::DiskProperties(model) => open::<disk_properties::DiskPropertiesView>(model, done, window, cx),
        Dialog::EntryProperties(model) => open::<entry_properties::EntryPropertiesView>(model, done, window, cx),
        Dialog::ErrorReport(model) => open::<simple::ErrorReportView>(model, done, window, cx),
        Dialog::Input(model) => open::<simple::InputView>(model, done, window, cx),
        Dialog::Message(model) => open::<simple::MessageView>(model, done, window, cx),
        Dialog::NewDisk(model) => open::<new_disk::NewDiskView>(model, done, window, cx),
        Dialog::Options(model) => open::<options::OptionsView>(model, done, window, cx),
        Dialog::Password(model) => open::<simple::PasswordView>(model, done, window, cx),
        Dialog::SelectFolder(model) => open::<select_folder::SelectFolderView>(model, done, window, cx),
    }
}

fn open<V: DialogView>(model: Entity<V::Model>, done: oneshot::Sender<()>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| V::new(model.clone(), window, cx));
    let done = Rc::new(Cell::new(Some(done)));
    let finish = done.clone();
    let first_focus = view.read(cx).first_focus().cloned();
    let id = window.open_dialog(cx, move |dialog, _, cx| {
        let (accepted, finish) = (view.clone(), finish.clone());
        dialog
            .title(view.read(cx).title(cx))
            .w(V::WIDTH)
            // The user could lose what is written by pressing outside.
            .overlay_closable(false)
            .on_ok(move |_, _, cx| {
                accepted.update(cx, |view, cx| view.accept(cx));
                false
            })
            .on_close(move |_, _, _| finish_with(&finish))
            .child(view.clone())
    });
    if let Some(focus) = first_focus {
        window.focus(&focus, cx);
    }
    let handle = window.window_handle();
    cx.subscribe(&model, move |_, _: &Closed, cx| {
        let done = done.clone();
        // The event can happen while the window is being updated.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| window.close_dialog_by_id(id, cx));
            finish_with(&done);
        });
    })
    .detach();
}

fn finish_with(done: &Cell<Option<oneshot::Sender<()>>>) {
    if let Some(done) = done.take() {
        let _ = done.send(());
    }
}
