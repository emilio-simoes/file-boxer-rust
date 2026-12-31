use std::sync::Arc;

use fileboxer::{DiskPath, Error, VirtualDisk};
use gpui_kit::{AppContext as _, Context, Task};

use super::{Closed, InputDialog};
use crate::{entries::FolderTree, errors::describe, services::Services, texts::tr};

/// Chooses a folder of a disk.
pub struct SelectFolderDialog {
    /// The title.
    pub title: String,
    /// The name of the root.
    pub disk_name: String,
    /// The folders of the disk.
    pub tree: FolderTree,
    /// The chosen folder.
    pub selected: DiskPath,
    /// What went wrong.
    pub error: String,
    /// Whether the user accepted the folder.
    pub is_accepted: bool,
    disk: Arc<VirtualDisk>,
    services: Services,
    show_hidden: bool,
}

impl SelectFolderDialog {
    /// Creates the dialog with a folder selected.
    ///
    /// # Errors
    /// If the disk cannot be read.
    pub fn new(
        title: &str,
        disk: Arc<VirtualDisk>,
        disk_name: String,
        selected: DiskPath,
        show_hidden: bool,
        services: Services,
    ) -> Result<Self, Error> {
        let mut tree = FolderTree::default();
        tree.reveal(&selected, &disk, show_hidden)?;
        tree.refresh(&disk, show_hidden)?;
        Ok(Self {
            title: title.trim_end_matches(['.', '…']).into(),
            disk_name,
            tree,
            selected,
            error: String::new(),
            is_accepted: false,
            disk,
            services,
            show_hidden,
        })
    }

    /// Chooses a folder.
    pub fn select(&mut self, path: DiskPath, cx: &mut Context<Self>) {
        self.selected = path;
        cx.notify();
    }

    /// Shows or hides the folders inside another.
    pub fn set_expanded(&mut self, path: &DiskPath, is_expanded: bool, cx: &mut Context<Self>) {
        if let Err(error) = self.tree.set_expanded(path, is_expanded, &self.disk, self.show_hidden) {
            self.error = describe(&error);
        }
        cx.notify();
    }

    /// Accepts the folder.
    pub fn accept(&mut self, cx: &mut Context<Self>) {
        self.is_accepted = true;
        cx.emit(Closed);
    }

    /// Asks for a name and creates a folder inside the chosen one.
    pub fn create_folder(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let (disk, parent, services) = (self.disk.clone(), self.selected.clone(), self.services.clone());
        cx.spawn(async move |this, cx| {
            let input = {
                let (disk, parent) = (disk.clone(), parent.clone());
                cx.new(|_| {
                    InputDialog::new(tr("CreateFolder"), tr("NewFolder").into(), move |name| {
                        parent.join(name).is_ok_and(|path| !disk.files().exists(path))
                    })
                })
            };
            services.show(input.clone(), cx).await;
            let Some(name) = input.read_with(cx, |input, _| input.is_accepted.then(|| input.value.clone())) else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let created = parent.join(&name).and_then(|path| {
                    disk.files().create_directory(&path)?;
                    this.tree.reveal(&path, &disk, this.show_hidden)?;
                    this.tree.refresh(&disk, this.show_hidden)?;
                    Ok(path)
                });
                match created {
                    Ok(path) => {
                        this.selected = path;
                        this.error.clear();
                    }
                    Err(error) => this.error = describe(&error),
                }
                cx.notify();
            });
        })
    }
}
