//! How the application looks.

mod dialogs;
mod disk;
mod drag;
mod entry_list;
mod fields;
mod grid;
mod icons;
mod main;
mod menus;
mod search;
mod theme;
mod tree;

pub use dialogs::WindowDialogs;
pub use disk::DiskView;
pub use entry_list::EntryListView;
pub use icons::Assets;
pub use main::{MINIMUM_SIZE, MainView};
pub use theme::{apply as apply_theme, apply_colors};
