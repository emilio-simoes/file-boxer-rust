//! The entries of a folder, in every way to show them.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Div, DragMoveEvent, Empty, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Pixels,
    Render, Role, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    assets::IconName,
    canvas,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex,
        input::{Input, InputEvent, InputState},
        menu::{ContextMenuExt as _, PopupMenu},
        scroll::ScrollableElement as _,
        tooltip::Tooltip,
        v_flex,
    },
    div, point,
    prelude::FluentBuilder as _,
    px,
};

use super::{
    drag::{DragPreview, DraggedEntries, drop_target},
    grid::Grid,
    icons::entry_icon,
};
use crate::{
    commands::{DiskCommand, LIST_CONTEXT},
    disk::{DiskModel, Location, SelectionRevealed, SortColumn},
    entries::{EntryItem, extension},
    settings::{SettingsStore, ViewMode},
    texts::tr,
};

const MINIMUM_NAME_WIDTH: f32 = 160.0;

/// The widths of the columns after the name: size, type and date. The disks share them.
pub struct Columns([f32; 3]);

impl Default for Columns {
    fn default() -> Self {
        Self([110.0, 140.0, 150.0])
    }
}

impl Columns {
    /// The widths that leave space for the names.
    fn fit(&self, width: f32) -> [f32; 3] {
        let available = (width - MINIMUM_NAME_WIDTH).max(0.0);
        let scale = (available / self.0.iter().sum::<f32>()).min(1.0);
        // Before the list has a size, any width is good.
        if width == 0.0 { self.0 } else { self.0.map(|column| column * scale) }
    }
}

/// The border before one of the columns, while it is dragged.
#[derive(Clone, Copy)]
struct ColumnBorder(usize);

/// The entries of a disk that are visible.
pub struct EntryListView {
    disk: Entity<DiskModel>,
    settings: Entity<SettingsStore>,
    columns: Entity<Columns>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    viewport: (f32, f32),
    location: Location,
    name: Option<Entity<InputState>>,
    /// The entry that is selected when the button is released, if nothing was dragged.
    to_select: Option<usize>,
    is_entry_pressed: bool,
}

impl EntryListView {
    /// Shows the entries of a disk.
    pub fn new(
        disk: Entity<DiskModel>,
        settings: Entity<SettingsStore>,
        columns: Entity<Columns>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(&disk, window, Self::disk_changed).detach();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        cx.observe(&columns, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&disk, |this, _, _: &SelectionRevealed, cx| this.reveal(cx)).detach();
        let location = disk.read(cx).location().clone();
        Self {
            disk,
            settings,
            columns,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            viewport: (0.0, 0.0),
            location,
            name: None,
            to_select: None,
            is_entry_pressed: false,
        }
    }

    /// What has the focus when the list has it.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    fn mode(&self, cx: &App) -> ViewMode {
        self.settings.read(cx).current().view_mode
    }

    fn grid(&self, cx: &App) -> Grid {
        Grid::new(self.mode(cx), self.viewport, self.disk.read(cx).entries().len())
    }

    /// How much is scrolled, and how much is visible.
    fn scrolled(&self, grid: &Grid) -> (f32, f32) {
        let offset = self.scroll.offset();
        if grid.is_sideways { (-f32::from(offset.x), self.viewport.0) } else { (-f32::from(offset.y), self.viewport.1) }
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        if let Some(cursor) = self.disk.read(cx).selection().cursor() {
            let grid = self.grid(cx);
            let (scrolled, length) = self.scrolled(&grid);
            if let Some(target) = grid.reveal(cursor, scrolled, length) {
                let target = px(-target);
                self.scroll.set_offset(if grid.is_sideways { point(target, px(0.)) } else { point(px(0.), target) });
            }
        }
        cx.notify();
    }

    fn disk_changed(&mut self, disk: Entity<DiskModel>, window: &mut Window, cx: &mut Context<Self>) {
        let model = disk.read(cx);
        if self.location != *model.location() {
            self.location = model.location().clone();
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        match (model.renaming(), &self.name) {
            (Some(renaming), None) => {
                let name = renaming.name.clone();
                let is_directory = model.entries()[renaming.position].entry.is_directory();
                self.begin_rename(&name, is_directory, window, cx);
                self.reveal(cx);
            }
            (None, Some(_)) => {
                self.name = None;
                window.focus(&self.focus, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn begin_rename(&mut self, name: &str, is_directory: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Most of the time the extension stays the same.
        let extension = if is_directory { "" } else { extension(name) };
        let start = if extension.is_empty() { name.len() } else { name.len() - extension.len() - 1 };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(0..start, cx);
        });
        cx.subscribe(&input, |this, input, event, cx| match event {
            InputEvent::Change => {
                let name = input.read(cx).value().to_string();
                this.disk.update(cx, |disk, _| disk.write_name(name));
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.end_rename(true, cx),
            InputEvent::Focus => {}
        })
        .detach();
        self.name = Some(input);
    }

    fn end_rename(&mut self, accept: bool, cx: &mut Context<Self>) {
        self.disk.update(cx, |disk, cx| disk.end_rename(accept, cx).detach());
    }

    // Keyboard and mouse

    fn press_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if self.name.is_some() {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                self.end_rename(false, cx);
            }
            return;
        }
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let grid = self.grid(cx);
        let (_, length) = self.scrolled(&grid);
        if let Some(distance) = grid.distance(&event.keystroke.key, length) {
            cx.stop_propagation();
            self.disk.update(cx, |disk, cx| {
                disk.select(|selection, count| selection.move_by(distance, count, modifiers.shift), cx);
            });
            self.reveal(cx);
        }
    }

    fn press_entry(&mut self, position: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.is_entry_pressed = true;
        self.to_select = None;
        if self.disk.read(cx).renaming().is_some_and(|renaming| renaming.position == position) {
            return;
        }
        window.focus(&self.focus, cx);
        let modifiers = event.modifiers;
        let toggles = modifiers.secondary(cx);
        let selection = self.disk.read(cx).selection();
        let is_selected = selection.contains(position);
        if event.button == MouseButton::Right {
            if is_selected {
                return;
            }
        } else if is_selected && selection.len() > 1 && !modifiers.modified() && event.click_count == 1 {
            // It can be the start of dragging all of them.
            self.to_select = Some(position);
            return;
        }
        self.disk.update(cx, |disk, cx| {
            disk.select(
                |selection, _| {
                    if event.button == MouseButton::Left && toggles {
                        selection.toggle(position);
                    } else if event.button == MouseButton::Left && modifiers.shift {
                        selection.extend_to(position);
                    } else {
                        selection.select(position);
                    }
                },
                cx,
            );
        });
    }

    fn press_list(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.is_entry_pressed) {
            window.focus(&self.focus, cx);
            self.disk.update(cx, |disk, cx| disk.select(|selection, _| selection.clear(), cx));
        }
    }

    fn click_entry(&mut self, position: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        if self.disk.read(cx).renaming().is_some() {
            return;
        }
        if event.click_count() == 2 {
            self.disk.update(cx, |disk, cx| disk.open(position, cx).detach());
        } else if let Some(position) = self.to_select.take() {
            self.disk.update(cx, |disk, cx| disk.select(|selection, _| selection.select(position), cx));
        }
    }

    // Parts

    fn name_of(&self, item: &EntryItem, is_renaming: bool) -> Div {
        match self.name.as_ref().filter(|_| is_renaming) {
            Some(name) => div().w_full().child(Input::new(name).id("new-name").aria_label(tr("Name")).xsmall()),
            None => div().min_w_0().truncate().child(SharedString::from(item.name().to_owned())),
        }
    }

    fn contents(&self, item: &EntryItem, mode: ViewMode, is_renaming: bool, cx: &App) -> AnyElement {
        let name = self.name_of(item, is_renaming);
        let muted = cx.theme().muted_foreground;
        match mode {
            ViewMode::Details => {
                let [size, kind, date] = self.columns.read(cx).fit(self.viewport.0);
                let cell = |width: f32| div().w(px(width)).flex_none().px_2().truncate().text_color(muted);
                h_flex()
                    .size_full()
                    .pl_2()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .pr_2()
                            .child(entry_icon(item.icon()))
                            .child(div().flex_1().min_w_0().child(name)),
                    )
                    .child(cell(size).text_right().child(item.size_text()))
                    .child(cell(kind).child(item.type_text()))
                    .child(cell(date).child(item.date_text()))
                    .into_any_element()
            }
            ViewMode::LargeIcons => v_flex()
                .size_full()
                .items_center()
                .p_2()
                .gap_1()
                .child(entry_icon(item.icon()).size_12())
                .child(if is_renaming {
                    name
                } else {
                    div()
                        .w_full()
                        .text_center()
                        .text_sm()
                        .line_clamp(2)
                        .child(SharedString::from(item.name().to_owned()))
                })
                .into_any_element(),
            ViewMode::SmallIcons | ViewMode::List => h_flex()
                .size_full()
                .px_2()
                .gap_2()
                .child(entry_icon(item.icon()))
                .child(div().flex_1().min_w_0().child(name))
                .into_any_element(),
            ViewMode::Tiles => h_flex()
                .size_full()
                .px_2()
                .gap_2()
                .child(entry_icon(item.icon()).size_10())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(name.font_semibold())
                        .child(div().text_sm().text_color(muted).truncate().child(item.details())),
                )
                .into_any_element(),
        }
    }

    fn entry(
        &self,
        position: usize,
        mode: ViewMode,
        selected: &Rc<[fileboxer::DiskPath]>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let disk = self.disk.read(cx);
        let item = &disk.entries()[position];
        let is_selected = disk.selection().contains(position);
        let has_cursor = disk.selection().cursor() == Some(position);
        let is_renaming = disk.renaming().is_some_and(|renaming| renaming.position == position);
        let path = &item.entry.path;
        let mut entry = div()
            .id(SharedString::from(format!("entry:{}", item.name())))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(item.name().to_owned()))
            .aria_selected(is_selected)
            .rounded_sm()
            .border_1()
            .border_color(cx.theme().transparent)
            .cursor_default()
            .when(item.entry.attributes.hidden, |entry| entry.opacity(0.5))
            .when(!is_selected, |entry| entry.hover(|style| style.bg(cx.theme().list_hover)))
            .when(is_selected, |entry| entry.bg(cx.theme().list_active))
            .when(has_cursor && is_selected, |entry| entry.border_color(cx.theme().list_active_border.opacity(0.35)))
            .child(self.contents(item, mode, is_renaming, cx));
        if item.is_open_folder() {
            entry = drop_target(entry, &self.disk, path, true);
        }
        if mode != ViewMode::Details {
            let tool_tip = item.tool_tip();
            entry = entry.tooltip(move |window, cx| Tooltip::new(tool_tip.clone()).build(window, cx));
        }
        if item.recycled.is_none() && !is_renaming {
            let paths = if is_selected { selected.clone() } else { Rc::from([path.clone()]) };
            let dragged = DraggedEntries { source: self.disk.clone(), paths };
            let item = item.clone();
            entry = entry
                .on_drag(dragged, move |dragged, _, _, cx| cx.new(|_| DragPreview::new(&item, dragged.paths.len())));
        }
        entry
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| this.press_entry(position, event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event, window, cx| this.press_entry(position, event, window, cx)),
            )
            .on_click(cx.listener(move |this, event, _, cx| this.click_entry(position, event, cx)))
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (sorted, is_descending) = self.disk.read(cx).sorting();
        let widths = self.columns.read(cx).fit(self.viewport.0);
        let names = [
            (SortColumn::Name, "Name"),
            (SortColumn::Size, "Size"),
            (SortColumn::Type, "Type"),
            (SortColumn::Date, "Date"),
        ];
        let cells: Vec<_> = names
            .into_iter()
            .enumerate()
            .map(|(position, (column, key))| {
                let arrow = if is_descending { IconName::ChevronDown } else { IconName::ChevronUp };
                h_flex()
                    .id(("column", position))
                    .role(Role::ColumnHeader)
                    .aria_label(tr(key))
                    .relative()
                    .h_full()
                    .px_2()
                    .gap_1()
                    .map(|cell| match position.checked_sub(1) {
                        Some(column) => cell.flex_none().w(px(widths[column])),
                        None => cell.flex_1().min_w_0(),
                    })
                    .when(column == SortColumn::Size, |cell| cell.justify_end())
                    .hover(|style| style.bg(cx.theme().list_hover))
                    .child(tr(key))
                    .when(column == sorted, |cell| cell.child(Icon::new(arrow).xsmall()))
                    .on_click(cx.listener(move |this, _, _, cx| this.disk.update(cx, |disk, cx| disk.sort(column, cx))))
                    .when_some(position.checked_sub(1), |cell, column| {
                        cell.child(
                            div()
                                .id(("border", column))
                                .absolute()
                                .left(px(-3.))
                                .top_0()
                                .h_full()
                                .w(px(6.))
                                .cursor_col_resize()
                                .child(div().ml(px(3.)).my_1().h(px(16.)).w(px(1.)).bg(cx.theme().border))
                                .on_drag(ColumnBorder(column), |_, _, _, cx| cx.new(|_| Empty))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .test_support(),
                        )
                    })
                    .test_support()
            })
            .collect();
        h_flex()
            .id("header")
            .h(px(26.))
            .flex_none()
            .w_full()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .border_b_1()
            .border_color(cx.theme().border)
            .children(cells)
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<ColumnBorder>, _, cx| {
                let ColumnBorder(column) = *event.drag(cx);
                let viewport = this.viewport.0;
                let distance = f32::from(event.bounds.right() - event.event.position.x);
                this.columns.update(cx, |columns, cx| {
                    columns.0 = columns.fit(viewport);
                    let after: f32 = columns.0[column + 1..].iter().sum();
                    columns.0[column] = (distance - after).clamp(50.0, 400.0);
                    cx.notify();
                });
            }))
    }

    fn menu(disk: &Entity<DiskModel>, focus: &FocusHandle, menu: PopupMenu, cx: &App) -> PopupMenu {
        use DiskCommand as C;

        let disk = disk.read(cx);
        let mut menu = menu.action_context(focus.clone());
        let common: &[&[(&str, DiskCommand)]] = if disk.is_in_recycle_bin() {
            &[
                &[("OpenEntry", C::Open)],
                &[("RestoreSelected", C::Restore), ("EmptyRecycleBin", C::EmptyRecycleBin)],
                &[("Delete", C::Delete)],
                &[("Properties", C::ShowProperties)],
            ]
        } else {
            &[
                &[("OpenEntry", C::Open)],
                &[
                    ("MenuAddFiles", C::AddFiles),
                    ("MenuCreateFolder", C::CreateFolder),
                    ("MenuImport", C::AddFolder),
                    ("MenuExport", C::Export),
                ],
                &[
                    ("Cut", C::Cut),
                    ("Copy", C::Copy),
                    ("Paste", C::Paste),
                    ("MoveTo", C::MoveTo),
                    ("CopyTo", C::CopyTo),
                ],
                &[("Rename", C::Rename), ("SendToRecycleBin", C::Recycle), ("Delete", C::Delete)],
                &[("Properties", C::ShowProperties)],
            ]
        };
        for (position, group) in common.iter().enumerate() {
            if position > 0 {
                menu = menu.separator();
            }
            for (key, command) in *group {
                menu = menu.menu_with_disabled(tr(key), command.action(), !disk.can(*command, cx));
            }
        }
        menu
    }

    fn measure(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            move |bounds: Bounds<Pixels>, window, cx| {
                let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let _ = this.update(cx, |this, cx| {
                    if this.viewport != size {
                        this.viewport = size;
                        cx.notify();
                        window.request_animation_frame();
                    }
                });
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

impl Render for EntryListView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.mode(cx);
        let grid = self.grid(cx);
        let (scrolled, length) = self.scrolled(&grid);
        let (width, height) = grid.size();
        let disk = self.disk.read(cx);
        let is_empty = disk.entries().is_empty();
        let selected: Rc<[_]> = disk.selected_paths().into();
        let entries: Vec<_> = grid
            .visible(scrolled, length)
            .map(|position| {
                let (left, top) = grid.position(position);
                self.entry(position, mode, &selected, cx)
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(grid.width))
                    .h(px(grid.height))
                    .test_support()
            })
            .collect();

        let mut list = div()
            .id("entries")
            .role(Role::ListBox)
            .track_focus(&self.focus)
            // In the box to rename, the keys edit the text.
            .when(self.name.is_none(), |list| list.key_context(LIST_CONTEXT))
            .on_key_down(cx.listener(Self::press_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_list))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::press_list))
            .size_full()
            .track_scroll(&self.scroll)
            .map(|list| if grid.is_sideways { list.overflow_x_scroll() } else { list.overflow_y_scroll() })
            .child(div().relative().w(px(width)).h(px(height)).children(entries));
        if let Location::Folder(folder) = &self.location {
            list = drop_target(list, &self.disk, folder, false);
        }
        let (disk, focus) = (self.disk.clone(), self.focus.clone());
        v_flex().size_full().when(mode == ViewMode::Details, |view| view.child(self.header(cx))).child(
            div()
                .id("list-area")
                .relative()
                .flex_1()
                .min_h_0()
                .child(self.measure(cx))
                .child(list)
                .when(is_empty, |area| {
                    area.child(
                        div()
                            .absolute()
                            .top(px(40.))
                            .w_full()
                            .text_center()
                            .text_color(cx.theme().muted_foreground)
                            .child(tr("EmptyFolder")),
                    )
                })
                .map(|area| {
                    if grid.is_sideways {
                        area.horizontal_scrollbar(&self.scroll)
                    } else {
                        area.vertical_scrollbar(&self.scroll)
                    }
                })
                .context_menu(move |menu, _, cx| Self::menu(&disk, &focus, menu, cx)),
        )
    }
}
