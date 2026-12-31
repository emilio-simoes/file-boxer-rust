//! The rows of a tree of folders.

use fileboxer::DiskPath;
use gpui_kit::{
    App, ClickEvent, Div, ElementId, InteractiveElement as _, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    assets::IconName,
    component::{ActiveTheme as _, Icon, Sizable as _, h_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    entries::{EntryIcon, TreeRow},
    views::icons::entry_icon,
};

/// The height of a row.
pub const ROW_HEIGHT: f32 = 26.0;

/// A row that can be selected.
pub fn row(
    id: impl Into<ElementId>,
    icon: EntryIcon,
    name: impl Into<SharedString>,
    depth: usize,
    is_selected: bool,
    cx: &App,
) -> Stateful<Div> {
    let name = name.into();
    #[allow(clippy::cast_precision_loss)]
    let indentation = px(4.0 + depth as f32 * 14.0);
    h_flex()
        .id(id)
        .role(gpui_kit::Role::TreeItem)
        .aria_label(name.clone())
        .aria_selected(is_selected)
        .h(px(ROW_HEIGHT))
        .w_full()
        .pl(indentation)
        .pr_2()
        .gap_1()
        .rounded_sm()
        .cursor_default()
        .hover(|style| style.bg(cx.theme().list_hover))
        .when(is_selected, |row| row.bg(cx.theme().list_active))
        .child(div().w(px(18.)).flex_none())
        .child(entry_icon(icon))
        .child(div().pl_1().truncate().child(name))
}

/// The row of a folder.
pub fn folder_row(
    item: &TreeRow,
    disk_name: &str,
    is_selected: bool,
    on_toggle: impl Fn(&DiskPath, bool, &mut Window, &mut App) + Clone + 'static,
    on_select: impl Fn(&DiskPath, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let (icon, name) =
        if item.path.is_root() { (EntryIcon::Disk, disk_name) } else { (EntryIcon::Folder, item.path.name()) };
    let (path, is_expanded, has_children) = (item.path.clone(), item.is_expanded, item.has_children);
    let (toggled, toggle) = (path.clone(), on_toggle.clone());
    #[allow(clippy::cast_precision_loss)]
    let left = px(4.0 + item.depth as f32 * 14.0);
    row(SharedString::from(format!("tree:{path}")), icon, name.to_owned(), item.depth, is_selected, cx)
        .when(item.is_hidden, |row| row.opacity(0.5))
        .on_click(move |event: &ClickEvent, window, cx| {
            on_select(&path, window, cx);
            if event.click_count() == 2 && has_children {
                on_toggle(&path, !is_expanded, window, cx);
            }
        })
        .when(has_children, |row| {
            let icon = if is_expanded { IconName::ChevronDown } else { IconName::ChevronRight };
            row.relative().child(
                div()
                    .id("toggle")
                    .absolute()
                    .left(left)
                    .top(px(4.))
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .hover(|style| style.bg(cx.theme().secondary_hover))
                    .child(Icon::new(icon).xsmall().text_color(cx.theme().muted_foreground))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        toggle(&toggled, !is_expanded, window, cx);
                    })
                    .test_support(),
            )
        })
}
