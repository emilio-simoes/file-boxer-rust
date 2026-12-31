use std::sync::Arc;

use fileboxer::{Attributes, Entry, Error, VirtualDisk};
use gpui_kit::Context;

use super::Closed;
use crate::{
    entries::{EntryIcon, EntryItem},
    errors::describe,
    formatting::{date, exact_size, yes_or_no},
    texts::{tr, tr_with},
};

/// The properties of a file or folder.
pub struct EntryPropertiesDialog {
    /// Its name.
    pub name: String,
    /// Whether it is hidden.
    pub is_hidden: bool,
    /// Whether it is read-only.
    pub is_read_only: bool,
    /// Its picture.
    pub icon: EntryIcon,
    /// Its other properties: names and values.
    pub values: Vec<(&'static str, String)>,
    /// What went wrong.
    pub error: String,
    /// Whether something changed.
    pub is_accepted: bool,
    disk: Arc<VirtualDisk>,
    entry: Entry,
    is_recycled: bool,
}

impl EntryPropertiesDialog {
    /// Reads the properties of an entry.
    ///
    /// # Errors
    /// If the entry does not exist any more.
    pub fn new(disk: Arc<VirtualDisk>, item: &EntryItem) -> Result<Self, Error> {
        let info = disk.info()?;
        let entry = item.entry.clone();
        let is_recycled = item.recycled.is_some();
        let mut values = vec![(tr("Type"), item.type_text()), (tr("Location"), entry.path.parent().to_string())];
        let mut compressed = None;
        if entry.is_file() {
            values.push((tr("Size"), exact_size(entry.length().unwrap_or_default())));
            values.push((tr("SizeOnDisk"), exact_size(entry.size_on_disk().unwrap_or_default())));
            compressed = Some(entry.is_compressed());
        } else if is_recycled {
            values.push((tr("Size"), exact_size(item.length.unwrap_or_default())));
        } else {
            let statistics = disk.files().statistics(&entry.path)?;
            values.push((tr("Size"), exact_size(statistics.length)));
            values.push((tr("SizeOnDisk"), exact_size(statistics.size_on_disk)));
            values.push((tr("Contents"), tr_with("FolderContents", &[&statistics.files, &statistics.directories])));
        }
        if !entry.owner.is_empty() {
            values.push((tr("Owner"), entry.owner.clone()));
        }
        values.push((tr("CreatedOn"), date(entry.created_on)));
        values.push((tr("ModifiedOn"), date(entry.modified_on)));
        values.push((tr("AccessedOn"), date(entry.accessed_on)));
        if let Some(is_compressed) = compressed {
            values.push((tr("Compressed"), yes_or_no(is_compressed).into()));
        }
        values.push((tr("Encrypted"), yes_or_no(info.is_encrypted()).into()));

        Ok(Self {
            name: if entry.path.is_root() { info.label } else { entry.name().into() },
            is_hidden: entry.attributes.hidden,
            is_read_only: entry.attributes.read_only,
            icon: item.icon(),
            values,
            error: String::new(),
            is_accepted: false,
            disk,
            entry,
            is_recycled,
        })
    }

    /// The title.
    pub fn title(&self) -> String {
        tr_with("PropertiesOf", &[&self.entry.name()])
    }

    /// Whether the name and attributes can be changed.
    pub fn can_edit(&self) -> bool {
        !self.is_recycled && !self.disk.is_read_only() && !self.entry.path.is_root()
    }

    /// Applies the changes.
    pub fn accept(&mut self, cx: &mut Context<Self>) {
        let attributes = Attributes { hidden: self.is_hidden, read_only: self.is_read_only };
        let is_renamed = self.name != self.entry.name();
        if self.can_edit() && (is_renamed || attributes != self.entry.attributes) {
            if let Err(error) = self.change(attributes, is_renamed) {
                self.error = describe(&error);
                cx.notify();
                return;
            }
            self.is_accepted = true;
        }
        cx.emit(Closed);
    }

    fn change(&self, attributes: Attributes, is_renamed: bool) -> Result<(), Error> {
        let transaction = self.disk.begin_transaction()?;
        if attributes != self.entry.attributes {
            self.disk.files().set_attributes(&self.entry.path, attributes)?;
        }
        if is_renamed {
            self.disk.files().rename(&self.entry.path, &self.name)?;
        }
        transaction.commit()
    }
}
