//! How an open disk looks.

use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Render, Role, ScrollStrategy, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, UniformListScrollHandle, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{InputEvent, InputState},
        progress::Progress,
        resizable::{h_resizable, resizable_panel},
        scroll::ScrollableElement as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use super::{
    drag::drop_target,
    entry_list::{Columns, EntryListView},
    fields::text,
    search::SearchView,
    tree,
};
use crate::{
    commands::DiskCommand,
    disk::{DiskModel, Location},
    entries::{EntryIcon, TreeStep},
    operations::Operations,
    search::SearchModel,
    settings::SettingsStore,
    texts::tr,
};

/// The view of a disk: its address, folders, entries and search.
pub struct DiskView {
    disk: Entity<DiskModel>,
    settings: Entity<SettingsStore>,
    list: Entity<EntryListView>,
    address: Entity<InputState>,
    shown_address: String,
    search: Option<(Entity<SearchModel>, Entity<SearchView>)>,
    tree_focus: FocusHandle,
    tree_scroll: UniformListScrollHandle,
}

impl DiskView {
    /// Shows a disk.
    pub fn new(
        disk: Entity<DiskModel>,
        settings: Entity<SettingsStore>,
        columns: Entity<Columns>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shown_address = disk.read(cx).address().to_owned();
        let address = cx.new(|cx| InputState::new(window, cx).default_value(shown_address.clone()));
        cx.subscribe(&address, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.go(cx);
            }
        })
        .detach();
        cx.observe_in(&disk, window, |this, _, window, cx| this.update(window, cx)).detach();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        let operations = disk.read(cx).operations().clone();
        cx.observe(&operations, |_, _, cx| cx.notify()).detach();
        let list = cx.new(|cx| EntryListView::new(disk.clone(), settings.clone(), columns, window, cx));
        let mut this = Self {
            disk,
            settings,
            list,
            address,
            shown_address,
            search: None,
            tree_focus: cx.focus_handle(),
            tree_scroll: UniformListScrollHandle::new(),
        };
        this.update(window, cx);
        this
    }

    /// Lets the list of entries use the keyboard.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.list.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
    }

    fn update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let disk = self.disk.read(cx);
        if disk.address() != self.shown_address {
            self.shown_address = disk.address().to_owned();
            let address = self.shown_address.clone();
            if let Some(position) = Self::tree_position(disk) {
                self.tree_scroll.scroll_to_item(position, ScrollStrategy::Nearest);
            }
            self.address.update(cx, |input, cx| input.set_value(address, window, cx));
        }
        let search = self.disk.read(cx).search().cloned();
        if search.as_ref() != self.search.as_ref().map(|(model, _)| model) {
            let is_closed = search.is_none();
            self.search = search.map(|model| (model.clone(), cx.new(|cx| SearchView::new(model, window, cx))));
            if is_closed {
                self.focus(window, cx);
            }
        }
        cx.notify();
    }

    fn go(&mut self, cx: &mut Context<Self>) {
        let address = self.address.read(cx).value().to_string();
        // If the address is not valid, the current one comes back.
        self.shown_address.clear();
        self.disk.update(cx, |disk, cx| {
            if !disk.is_busy(cx) {
                disk.go_to(&address, cx).detach();
            }
        });
    }

    fn tree_position(disk: &DiskModel) -> Option<usize> {
        match disk.location() {
            Location::Folder(path) => disk.tree().position(path),
            Location::RecycleBin => Some(disk.tree().rows().len()),
        }
    }

    fn press_in_tree(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let disk = self.disk.read(cx);
        if disk.is_busy(cx) || event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let last = disk.tree().rows().last().map(|row| row.path.clone());
        let step = match (disk.location(), key) {
            (Location::RecycleBin, "up") => last.map(TreeStep::Select),
            (Location::RecycleBin, "home") => Some(TreeStep::Select(fileboxer::DiskPath::root())),
            (Location::RecycleBin, _) => None,
            (Location::Folder(path), "down") if last.as_ref() == Some(path) => {
                cx.stop_propagation();
                return self.disk.update(cx, |disk, cx| disk.navigate(Location::RecycleBin, cx));
            }
            (Location::Folder(path), _) => disk.tree().step(path, key),
        };
        if let Some(step) = step {
            cx.stop_propagation();
            self.disk.update(cx, |disk, cx| match step {
                TreeStep::Select(path) => disk.navigate(Location::Folder(path), cx),
                TreeStep::Expand(path, is_expanded) => disk.set_expanded(&path, is_expanded, cx),
            });
        }
    }

    fn address_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let buttons = [
            ("Back", IconName::ArrowLeft, DiskCommand::GoBack),
            ("Forward", IconName::ArrowRight, DiskCommand::GoForward),
            ("Up", IconName::ArrowUp, DiskCommand::GoUp),
            ("Refresh", IconName::RefreshCw, DiskCommand::Refresh),
        ]
        .map(|(key, icon, command)| {
            Button::new(key)
                .icon(icon)
                .ghost()
                .small()
                .tooltip(tr(key))
                .accessibility_label(tr(key))
                .disabled(!self.disk.read(cx).can(command, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.disk.update(cx, |disk, cx| disk.run(command, cx).detach());
                }))
        });
        h_flex()
            .flex_none()
            .p_1p5()
            .gap_1()
            .children(buttons)
            .child(div().flex_1().min_w_0().px_1().child(text("address", tr("Address"), &self.address).small()))
            .child(
                Button::new("go").outline().small().label(tr("Go")).on_click(cx.listener(|this, _, _, cx| this.go(cx))),
            )
    }

    fn tree(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let disk = self.disk.clone();
        let rows = uniform_list("folders", self.disk.read(cx).tree().rows().len() + 1, move |range, _, cx| {
            let model = disk.read(cx);
            let folders = model.tree().rows();
            range
                .map(|position| {
                    let Some(item) = folders.get(position) else {
                        let bin = disk.clone();
                        let is_selected = model.is_in_recycle_bin();
                        let name = tr("RecycleBin");
                        return tree::row("tree:bin", EntryIcon::RecycleBin, name, 0, is_selected, cx)
                            .on_click(move |_, _, cx| {
                                bin.update(cx, |disk, cx| disk.navigate(Location::RecycleBin, cx))
                            })
                            .test_support();
                    };
                    let is_selected = matches!(model.location(), Location::Folder(path) if *path == item.path);
                    let (toggled, selected) = (disk.clone(), disk.clone());
                    let row = tree::folder_row(
                        item,
                        model.title(),
                        is_selected,
                        move |path, is_expanded, _, cx| {
                            toggled.update(cx, |disk, cx| disk.set_expanded(path, is_expanded, cx));
                        },
                        move |path, _, cx| {
                            selected.update(cx, |disk, cx| {
                                if !matches!(disk.location(), Location::Folder(current) if current == path) {
                                    disk.navigate(Location::Folder(path.clone()), cx);
                                }
                            });
                        },
                        cx,
                    );
                    drop_target(row, &disk, &item.path, true).test_support()
                })
                .collect()
        })
        .track_scroll(&self.tree_scroll)
        .size_full();
        div()
            .id("tree")
            .role(Role::Tree)
            .aria_label(tr("FolderTree"))
            .track_focus(&self.tree_focus)
            .on_key_down(cx.listener(Self::press_in_tree))
            .size_full()
            .p_1()
            .child(rows)
            .vertical_scrollbar(&self.tree_scroll)
    }

    fn progress(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let operations = self.disk.read(cx).operations();
        let running = operations.read(cx).running()?;
        let card = v_flex()
            .w(px(420.))
            .p_5()
            .gap_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_lg()
            .child(
                h_flex()
                    .font_semibold()
                    .child(div().flex_1().child(running.description.clone()))
                    .child(format!("{:.0} %", running.percentage)),
            )
            .child(Progress::new("operation").value(running.percentage))
            .child(
                div()
                    .h_5()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(running.current_item.clone()),
            )
            .child(h_flex().justify_end().child(cancel_button("cancel-operation", operations)));
        Some(
            div()
                .id("progress")
                .absolute()
                .inset_0()
                // Nothing behind can be used until it ends.
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(cx.theme().background.opacity(0.6))
                .child(card),
        )
    }
}

/// The button that stops an operation.
pub fn cancel_button(id: &'static str, operations: &Entity<Operations>) -> Button {
    let operations = operations.clone();
    Button::new(id).outline().small().label(tr("Cancel")).on_click(move |_, _, cx| operations.read(cx).cancel())
}

impl Render for DiskView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_tree = self.settings.read(cx).current().show_folder_tree;
        let panes = h_resizable("panes")
            .child(
                resizable_panel()
                    .size(px(220.))
                    .size_range(px(120.)..px(600.))
                    .visible(shows_tree)
                    .child(self.tree(cx)),
            )
            .child(resizable_panel().child(self.list.clone()))
            .when_some(self.search.as_ref(), |panes, (_, search)| {
                panes.child(resizable_panel().size(px(360.)).size_range(px(300.)..px(700.)).child(search.clone()))
            });
        div()
            .size_full()
            .relative()
            .child(
                v_flex()
                    .size_full()
                    .child(self.address_bar(cx))
                    .child(div().flex_1().min_h_0().border_t_1().border_color(cx.theme().border).child(panes)),
            )
            .children(self.progress(cx))
    }
}
