use std::sync::Arc;

use fileboxer::{DiskInfo, Error, VirtualDisk};
use gpui_kit::{AppContext as _, Context, Task};

use super::{Closed, MessageKind};
use crate::{
    errors::describe,
    formatting::{date, exact_size, percentage, size},
    services::Services,
    texts::{tr, tr_with},
};

/// The properties of a disk.
pub struct DiskPropertiesDialog {
    /// The label.
    pub label: String,
    /// What the disk says about itself.
    pub info: DiskInfo,
    /// What went wrong.
    pub error: String,
    /// Whether something changed.
    pub is_accepted: bool,
    disk: Arc<VirtualDisk>,
    services: Services,
}

impl DiskPropertiesDialog {
    /// Reads the properties of a disk.
    ///
    /// # Errors
    /// If the disk cannot be read.
    pub fn new(disk: Arc<VirtualDisk>, services: Services) -> Result<Self, Error> {
        let info = disk.info()?;
        Ok(Self { label: info.label.clone(), info, error: String::new(), is_accepted: false, disk, services })
    }

    /// The title.
    pub fn title(&self) -> String {
        tr_with("PropertiesOf", &[&self.info.label])
    }

    /// Whether the label can be changed.
    pub fn can_edit(&self) -> bool {
        !self.disk.is_read_only()
    }

    /// Whether there is a password to change.
    pub fn can_change_password(&self) -> bool {
        self.can_edit() && self.info.is_encrypted()
    }

    /// The other properties: names and values.
    pub fn values(&self) -> Vec<(&'static str, String)> {
        let algorithm =
            |is_used: bool, name: String| if is_used { format!("{} ({name})", tr("Yes")) } else { tr("No").into() };
        let mut values = vec![
            (tr("Location"), self.info.location.display().to_string()),
            (tr("CreatedOn"), date(self.info.created_on)),
            (tr("ClusterSize"), size(self.info.cluster_size.bytes())),
            (tr("Compressed"), algorithm(self.info.is_compressed(), format!("{:?}", self.info.compression))),
            (tr("Encrypted"), algorithm(self.info.is_encrypted(), format!("{:?}", self.info.encryption))),
            (tr("Fragmentation"), percentage(self.info.fragmentation)),
        ];
        if !self.info.owner.is_empty() {
            values.insert(0, (tr("Owner"), self.info.owner.clone()));
        }
        values
    }

    /// The used part of the maximum size, from 0 to 1.
    #[allow(clippy::cast_precision_loss)]
    pub fn used_fraction(&self) -> f64 {
        (self.info.used_space as f64 / self.info.maximum_length as f64).clamp(0.0, 1.0)
    }

    /// The used, free and maximum sizes: names and values.
    pub fn sizes(&self) -> [(&'static str, String); 3] {
        [
            (tr("UsedSpace"), exact_size(self.info.used_space)),
            (tr("FreeSpace"), exact_size(self.info.free_space())),
            (tr("MaximumSize"), exact_size(self.info.maximum_length)),
        ]
    }

    /// Asks for a new password.
    pub fn change_password(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let (disk, services) = (self.disk.clone(), self.services.clone());
        cx.spawn(async move |_, cx| {
            let dialog = cx.new(|_| ChangePasswordDialog::new(disk));
            services.show(dialog.clone(), cx).await;
            if dialog.read_with(cx, |dialog, _| dialog.is_accepted) {
                services.message(tr("ChangePassword"), tr("PasswordChanged"), MessageKind::Information, cx).await;
            }
        })
    }

    /// Applies the changes.
    pub fn accept(&mut self, cx: &mut Context<Self>) {
        if self.can_edit() && self.label != self.info.label {
            if let Err(error) = self.disk.set_label(self.label.trim()) {
                self.error = describe(&error);
                cx.notify();
                return;
            }
            self.is_accepted = true;
        }
        cx.emit(Closed);
    }
}

/// Changes the password of a disk.
pub struct ChangePasswordDialog {
    /// The password in use.
    pub current: String,
    /// The password to use from now on.
    pub new: String,
    /// The same as the new password.
    pub confirmation: String,
    /// What went wrong.
    pub error: String,
    /// Whether the password is being changed.
    pub is_changing: bool,
    /// Whether the password was changed.
    pub is_accepted: bool,
    disk: Arc<VirtualDisk>,
}

impl ChangePasswordDialog {
    /// Creates the dialog for a disk.
    pub fn new(disk: Arc<VirtualDisk>) -> Self {
        Self {
            current: String::new(),
            new: String::new(),
            confirmation: String::new(),
            error: String::new(),
            is_changing: false,
            is_accepted: false,
            disk,
        }
    }

    /// Changes the password.
    pub fn accept(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.is_changing {
            return Task::ready(());
        }
        cx.notify();
        if self.new.is_empty() {
            self.error = tr("ErrorPasswordMissing").into();
            return Task::ready(());
        }
        if self.new != self.confirmation {
            self.error = tr("ErrorPasswordsDiffer").into();
            return Task::ready(());
        }
        self.error.clear();
        self.is_changing = true;
        let (disk, current, new) = (self.disk.clone(), self.current.clone(), self.new.clone());
        // Deriving the keys is slow on purpose.
        let change = cx.background_executor().spawn(async move { disk.change_password(&current, &new) });
        cx.spawn(async move |this, cx| {
            let result = change.await;
            let _ = this.update(cx, |this, cx| {
                this.is_changing = false;
                match result {
                    Ok(()) => {
                        this.is_accepted = true;
                        cx.emit(Closed);
                    }
                    Err(error) => this.error = describe(&error),
                }
                cx.notify();
            });
        })
    }
}
