//! What the dialogs know and do, apart from how they look.

mod disk_properties;
mod entry_properties;
mod new_disk;
mod options;
mod select_folder;
mod simple;

pub use disk_properties::{ChangePasswordDialog, DiskPropertiesDialog};
pub use entry_properties::EntryPropertiesDialog;
pub use new_disk::{NewDiskDialog, NewDiskPage};
pub use options::OptionsDialog;
pub use select_folder::SelectFolderDialog;
pub use simple::{AboutDialog, ErrorReportDialog, InputDialog, MessageDialog, MessageKind, PasswordDialog};

use gpui_kit::{Entity, EventEmitter};

/// The event of a dialog that must be closed.
#[derive(Debug)]
pub struct Closed;

macro_rules! dialogs {
    ($($name:ident($type:ident)),* $(,)?) => {
        /// A dialog of any type.
        #[derive(Clone)]
        pub enum Dialog {
            $(#[allow(missing_docs)] $name(Entity<$type>),)*
        }

        $(
            impl EventEmitter<Closed> for $type {}

            impl From<Entity<$type>> for Dialog {
                fn from(dialog: Entity<$type>) -> Self {
                    Self::$name(dialog)
                }
            }
        )*
    };
}

dialogs! {
    About(AboutDialog),
    ChangePassword(ChangePasswordDialog),
    DiskProperties(DiskPropertiesDialog),
    EntryProperties(EntryPropertiesDialog),
    ErrorReport(ErrorReportDialog),
    Input(InputDialog),
    Message(MessageDialog),
    NewDisk(NewDiskDialog),
    Options(OptionsDialog),
    Password(PasswordDialog),
    SelectFolder(SelectFolderDialog),
}
