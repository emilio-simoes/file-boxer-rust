//! What happens when something is dragged to a folder: entries are moved, or copied with Ctrl, and files of the computer are
//! added.

use std::{any::Any, rc::Rc};

use fileboxer::DiskPath;
use gpui_kit::{
    App, Context, Entity, ExternalPaths, InteractiveElement, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window,
    component::{ActiveTheme as _, h_flex},
};

use crate::{disk::DiskModel, entries::EntryItem, texts::tr_with, views::icons::entry_icon};

/// Entries that are being dragged.
#[derive(Clone)]
pub struct DraggedEntries {
    /// The disk that has them.
    pub source: Entity<DiskModel>,
    /// Where they are.
    pub paths: Rc<[DiskPath]>,
}

/// What is shown under the pointer.
pub struct DragPreview {
    icon: crate::entries::EntryIcon,
    text: SharedString,
}

impl DragPreview {
    /// Shows an entry, and how many there are if it is not alone.
    pub fn new(item: &EntryItem, count: usize) -> Self {
        let text = if count > 1 { tr_with("SelectionStatus", &[&count, &item.name()]) } else { item.name().to_owned() };
        Self { icon: item.icon(), text: text.into() }
    }
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md()
            .child(entry_icon(self.icon))
            .child(self.text.clone())
    }
}

/// Lets an element receive what is dropped, to put it in a folder of a disk.
pub fn drop_target<E: InteractiveElement>(
    element: E,
    disk: &Entity<DiskModel>,
    folder: &DiskPath,
    highlight: bool,
) -> E {
    let accepts = {
        let (disk, folder) = (disk.clone(), folder.clone());
        move |value: &dyn Any, cx: &App| can_drop(value, &disk, &folder, cx)
    };
    let (entries_style, files_style) = (accepts.clone(), accepts.clone());
    let (entries_disk, entries_folder) = (disk.clone(), folder.clone());
    let (files_disk, files_folder) = (disk.clone(), folder.clone());
    element
        .can_drop(move |value, _, cx| accepts(value, cx))
        .drag_over::<DraggedEntries>(move |style, value, _, cx| {
            if highlight && entries_style(value, cx) { style.bg(cx.theme().drop_target) } else { style }
        })
        .drag_over::<ExternalPaths>(move |style, value, _, cx| {
            if highlight && files_style(value, cx) { style.bg(cx.theme().drop_target) } else { style }
        })
        .on_drop(move |dragged: &DraggedEntries, window, cx| {
            let (disk, folder, dragged) = (entries_disk.clone(), entries_folder.clone(), dragged.clone());
            let modifiers = window.modifiers();
            let is_move = !(modifiers.control || modifiers.secondary(cx));
            cx.spawn(async move |cx| {
                DiskModel::transfer(&disk, &dragged.source, dragged.paths.to_vec(), folder, is_move, cx).await;
            })
            .detach();
        })
        .on_drop(move |files: &ExternalPaths, _, cx| {
            let (disk, folder, files) = (files_disk.clone(), files_folder.clone(), files.paths().to_vec());
            cx.spawn(async move |cx| DiskModel::import(&disk, files, folder, cx).await).detach();
        })
}

fn can_drop(value: &dyn Any, disk: &Entity<DiskModel>, folder: &DiskPath, cx: &App) -> bool {
    if disk.read(cx).disk().is_read_only() {
        return false;
    }
    match value.downcast_ref::<DraggedEntries>() {
        // A folder cannot go inside itself.
        Some(dragged) => {
            dragged.source != *disk || !dragged.paths.iter().any(|path| path == folder || folder.is_descendant_of(path))
        }
        None => value.is::<ExternalPaths>(),
    }
}
