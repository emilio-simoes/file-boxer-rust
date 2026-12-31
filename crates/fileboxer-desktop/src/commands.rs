//! What the menus, buttons and keys can do.

use std::{path::PathBuf, rc::Rc};

use gpui_kit::{Action, App, InteractiveElement, KeyBinding, Window};

/// Runs a command.
pub type Handler<C> = Rc<dyn Fn(C, &mut Window, &mut App)>;

macro_rules! commands {
    ($(#[$documentation:meta])* $type:ident in $module:ident { $($name:ident),* $(,)? }) => {
        /// The commands as actions, to use them in menus and keys.
        #[allow(missing_docs)]
        pub mod $module {
            gpui_kit::actions!(fileboxer, [$($name),*]);
        }

        $(#[$documentation])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[allow(missing_docs)]
        pub enum $type { $($name),* }

        impl $type {
            /// Every command.
            pub const ALL: &[Self] = &[$(Self::$name),*];

            /// The action of the command.
            pub fn action(self) -> Box<dyn Action> {
                match self { $(Self::$name => Box::new($module::$name)),* }
            }

            /// Makes an element, and what is inside it, able to run the command.
            pub fn listen<E: InteractiveElement>(self, element: E, handler: &Handler<Self>) -> E {
                let handler = handler.clone();
                match self {
                    $(Self::$name => element.on_action(move |_: &$module::$name, window, cx| handler(self, window, cx))),*
                }
            }
        }
    };
}

commands! {
    /// What can be done with a disk and its entries.
    DiskCommand in disk_actions {
        GoBack, GoForward, GoUp, Refresh, Open, AddFiles, AddFolder, CreateFolder, Export, Rename, Recycle, Delete, Restore,
        EmptyRecycleBin, Cut, Copy, Paste, SelectAll, MoveTo, CopyTo, ShowProperties, ShowDiskProperties, Search, Format,
        Defragment, Verify, BackUp,
    }
}

commands! {
    /// What can be done with the application.
    AppCommand in app_actions {
        NewDisk, OpenDisk, CloseDisk, CloseAll, Exit, ShowLargeIcons, ShowSmallIcons, ShowList, ShowDetails, ShowTiles,
        ToggleFolderTree, ToggleLog, BackUpFile, RestoreBackup, ShowOptions, ShowAbout, SaveLog, ClearLog, SaveAndClearLog,
        ToggleSaveLogOnExit,
    }
}

/// Opens a disk of the recent ones.
#[derive(Clone, Debug, PartialEq, Eq, Action)]
#[action(namespace = fileboxer, no_json)]
pub struct OpenRecent(pub PathBuf);

/// Shows one of the open disks.
#[derive(Clone, Debug, PartialEq, Eq, Action)]
#[action(namespace = fileboxer, no_json)]
pub struct ActivateDisk(pub usize);

/// The keys only work in the list of entries.
pub const LIST_CONTEXT: &str = "EntryList";

/// A key with Ctrl, or Command on macOS.
macro_rules! secondary {
    ($key:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $key) } else { concat!("ctrl-", $key) }
    };
}

/// Gives keys to the commands.
pub fn bind_keys(cx: &mut App) {
    use app_actions::{CloseDisk, NewDisk, OpenDisk};
    use disk_actions::{
        AddFiles, Copy, CopyTo, CreateFolder, Cut, Delete, GoBack, GoForward, GoUp, MoveTo, Open, Paste, Recycle,
        Refresh, Rename, Search, SelectAll, ShowDiskProperties, ShowProperties,
    };
    let list = Some(LIST_CONTEXT);
    cx.bind_keys([
        KeyBinding::new(secondary!("n"), NewDisk, None),
        KeyBinding::new(secondary!("o"), OpenDisk, None),
        KeyBinding::new("shift-f4", CloseDisk, None),
        KeyBinding::new(secondary!("shift-p"), ShowDiskProperties, None),
        KeyBinding::new(secondary!("p"), ShowProperties, None),
        KeyBinding::new(secondary!("f"), Search, None),
        KeyBinding::new(secondary!("f10"), CreateFolder, None),
        KeyBinding::new(secondary!("shift-f10"), AddFiles, None),
        KeyBinding::new(secondary!("shift-x"), MoveTo, None),
        KeyBinding::new(secondary!("shift-c"), CopyTo, None),
        KeyBinding::new("f5", Refresh, None),
        KeyBinding::new("enter", Open, list),
        KeyBinding::new("backspace", GoUp, list),
        KeyBinding::new("alt-left", GoBack, list),
        KeyBinding::new("alt-right", GoForward, list),
        KeyBinding::new("f2", Rename, list),
        KeyBinding::new("delete", Recycle, list),
        KeyBinding::new("shift-delete", Delete, list),
        KeyBinding::new(secondary!("x"), Cut, list),
        KeyBinding::new(secondary!("c"), Copy, list),
        KeyBinding::new(secondary!("v"), Paste, list),
        KeyBinding::new(secondary!("a"), SelectAll, list),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new(secondary!("q"), app_actions::Exit, None),
        KeyBinding::new(secondary!("w"), CloseDisk, None),
        KeyBinding::new(secondary!("backspace"), Recycle, list),
    ]);
}
