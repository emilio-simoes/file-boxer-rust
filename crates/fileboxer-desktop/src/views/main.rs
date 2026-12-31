//! The main window.

use std::{collections::HashMap, iter, path::Path, rc::Rc, time::Duration};

use fileboxer::VirtualDisk;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Decorations, Entity, EntityId, ExternalPaths, FocusHandle,
    InteractiveElement as _, IntoElement, Keystroke, KeystrokeEvent, Modifiers, ParentElement as _, Pixels, Render,
    ScrollStrategy, SharedString, Size, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    UniformListScrollHandle, Window, WindowBounds,
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, GlobalState, Sizable as _, StyledExt as _, TitleBar, WindowExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::AppMenuBar,
        progress::Progress,
        scroll::ScrollableElement as _,
        separator::Separator,
        set_locale,
        tab::{Tab, TabBar},
        tooltip::Tooltip,
        v_flex,
    },
    div, img,
    prelude::FluentBuilder as _,
    px, size, uniform_list,
};

use super::{
    disk::{DiskView, cancel_button},
    entry_list::Columns,
    icons::{BLUE, GREEN, LOGO, ORANGE, RED, color_of},
    menus::MenuState,
    theme,
};
use crate::{
    application::{Application, ExitRequested},
    commands::{ActivateDisk, AppCommand, DiskCommand, Handler, OpenRecent},
    texts::{Language, language, tr},
};

/// The smallest window where everything fits.
pub const MINIMUM_SIZE: Size<Pixels> = size(px(640.), px(400.));

/// The contents of the main window.
pub struct MainView {
    application: Entity<Application>,
    views: HashMap<EntityId, Entity<DiskView>>,
    active: Option<EntityId>,
    columns: Entity<Columns>,
    menu_bar: Entity<AppMenuBar>,
    menus: Option<MenuState>,
    language: Option<Language>,
    title: String,
    log_length: usize,
    log_scroll: UniformListScrollHandle,
    focus: FocusHandle,
    run: Handler<AppCommand>,
    run_on_disk: Handler<DiskCommand>,
    is_closing: bool,
    can_close: bool,
}

impl MainView {
    /// Shows the application.
    pub fn new(application: Entity<Application>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&application, window, |this, _, window, cx| this.update(window, cx)).detach();
        let settings = application.read(cx).services().settings.clone();
        cx.observe_in(&settings, window, |this, _, window, cx| this.update(window, cx)).detach();
        let clipboard = application.read(cx).services().clipboard.clone();
        cx.observe_in(&clipboard, window, |this, _, window, cx| this.update(window, cx)).detach();
        let log = application.read(cx).log().clone();
        cx.observe(&log, |_, _, cx| cx.notify()).detach();
        let operations = application.read(cx).operations().clone();
        cx.observe_in(&operations, window, |this, _, window, cx| this.update(window, cx)).detach();
        cx.subscribe_in(&application, window, |this, _, _: &ExitRequested, window, cx| this.close(window, cx)).detach();
        cx.observe_window_appearance(window, |_, window, cx| theme::apply(Some(window), cx)).detach();
        if cfg!(target_os = "linux") {
            cx.observe_window_bounds(window, |_, window, cx| Self::draw_again(window, cx)).detach();
            Self::draw_again(window, cx);
        }
        if !cfg!(target_os = "macos") {
            cx.observe_keystrokes(Self::open_menu).detach();
        }
        cx.on_focus_lost(window, |this, window, cx| this.restore_focus(window, cx)).detach();
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| {
                if !this.can_close {
                    this.close(window, cx);
                }
                this.can_close
            })
            .unwrap_or(true)
        });

        let (run, run_on_disk) = {
            let (first, second) = (application.clone(), application.clone());
            let run: Handler<AppCommand> = Rc::new(move |command, _, cx| {
                first.update(cx, |application, cx| application.run(command, cx).detach());
            });
            let run_on_disk: Handler<DiskCommand> = Rc::new(move |command, _, cx| {
                if let Some(disk) = second.read(cx).active_disk().cloned() {
                    disk.update(cx, |disk, cx| disk.run(command, cx).detach());
                }
            });
            (run, run_on_disk)
        };
        let this = Self {
            application,
            views: HashMap::new(),
            active: None,
            columns: cx.new(|_| Columns::default()),
            menu_bar: AppMenuBar::new(cx),
            menus: None,
            language: None,
            title: String::new(),
            log_length: 0,
            log_scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            run,
            run_on_disk,
            is_closing: false,
            can_close: false,
        };
        // The window is not complete yet.
        cx.defer_in(window, Self::update);
        window.focus(&this.focus, cx);
        this
    }

    /// Opens a menu with Alt and its letter.
    ///
    /// The menu bar of GPUI Component has no letters, so this presses the keys that it knows.
    fn open_menu(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_in_menu =
            event.context_stack.iter().any(|item| item.contains("PopupMenu") || item.contains("AppMenuBar"));
        if event.keystroke.modifiers != Modifiers::alt()
            || event.action.is_some()
            || is_in_menu
            || window.has_active_dialog(cx)
        {
            return;
        }
        let Some(position) = self.menus.as_ref().and_then(|menus| menus.position_of(&event.keystroke.key)) else {
            return;
        };
        cx.stop_propagation();
        window.defer(cx, move |window, cx| {
            let keys = iter::once("f10").chain(iter::repeat_n("right", position)).chain(iter::once("down"));
            for key in keys.filter_map(|key| Keystroke::parse(key).ok()) {
                window.dispatch_keystroke(key, cx);
            }
        });
    }

    /// Draws the window again when its size settles.
    ///
    /// GPUI 0.3 loses a frame that it draws while X11 changes the size of the window, and does not draw it again until
    /// something changes, so the window could keep showing what it had when it opened.
    fn draw_again(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            for delay in [100, 400, 1000] {
                cx.background_executor().timer(Duration::from_millis(delay)).await;
                if cx.update(|window, _| window.refresh()).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Shows what changed.
    fn update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.language != Some(language()) {
            self.language = Some(language());
            set_locale(match language() {
                Language::Portuguese => "pt-BR",
                other => other.code(),
            });
            // Some controls keep their texts.
            self.views.clear();
            self.active = None;
        }

        let application = self.application.read(cx);
        let settings = application.services().settings.clone();
        let disks = application.disks().to_vec();
        let active = application.active_disk().map(Entity::entity_id);
        let title = application.title(cx);
        self.views.retain(|id, _| disks.iter().any(|disk| disk.entity_id() == *id));
        for disk in disks {
            if !self.views.contains_key(&disk.entity_id()) {
                let columns = self.columns.clone();
                cx.observe_in(&disk, window, |this, _, window, cx| this.update(window, cx)).detach();
                let view = cx.new(|cx| DiskView::new(disk.clone(), settings.clone(), columns, window, cx));
                self.views.insert(disk.entity_id(), view);
            }
        }
        if self.active != active {
            self.active = active;
            self.restore_focus(window, cx);
        }
        if self.title != title {
            window.set_window_title(&title);
            self.title = title;
        }
        self.update_menus(cx);
        cx.notify();
    }

    fn update_menus(&mut self, cx: &mut Context<Self>) {
        let state = MenuState::new(self.application.read(cx), cx);
        if self.menus.as_ref() == Some(&state) {
            return;
        }
        cx.set_menus(state.menus());
        if !cfg!(target_os = "macos") {
            GlobalState::global_mut(cx).set_app_menus(state.menus().into_iter().map(gpui_kit::Menu::owned).collect());
            self.menu_bar.update(cx, AppMenuBar::reload);
        }
        self.menus = Some(state);
    }

    fn active_view(&self) -> Option<&Entity<DiskView>> {
        self.active.and_then(|id| self.views.get(&id))
    }

    /// The commands need something with the focus.
    fn restore_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        // A dialog keeps the keyboard, or the keys would change what is behind it.
        if window.has_active_dialog(cx) {
            return;
        }
        match self.active_view().cloned() {
            Some(view) => view.update(cx, |view, cx| view.focus(window, cx)),
            None => window.focus(&self.focus, cx),
        }
    }

    /// Closes the window. The operations stop and the disks are closed before.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.is_closing, true) {
            return;
        }
        let is_maximized = window.is_maximized();
        let (WindowBounds::Windowed(bounds) | WindowBounds::Maximized(bounds) | WindowBounds::Fullscreen(bounds)) =
            window.window_bounds();
        let shut_down = self.application.update(cx, |application, cx| {
            application.change_settings(
                |settings| {
                    settings.is_window_maximized = is_maximized;
                    settings.window_width = bounds.size.width.into();
                    settings.window_height = bounds.size.height.into();
                },
                cx,
            );
            application.shut_down(cx)
        });
        cx.spawn_in(window, async move |this, cx| {
            shut_down.await;
            let _ = this.update_in(cx, |this, window, _| {
                this.can_close = true;
                window.remove_window();
            });
            // On macOS the applications stay open without windows, but this one has nothing to do then.
            cx.update(|_, cx| cx.quit()).ok();
        })
        .detach();
    }

    fn open_files(&self, files: &ExternalPaths, cx: &mut App) {
        let is_disk = |path: &&std::path::PathBuf| {
            path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(VirtualDisk::FILE_EXTENSION))
        };
        let disks: Vec<_> = files.paths().iter().filter(is_disk).cloned().collect();
        self.application.update(cx, |application, cx| application.request(disks, cx).detach());
    }

    // Parts

    fn title_bar(&self, window: &Window) -> impl IntoElement + use<> {
        // Some desktops of Linux always add their own title bar.
        let has_other_title = cfg!(target_os = "linux") && matches!(window.window_decorations(), Decorations::Server);
        TitleBar::new()
            .on_close_window({
                let run = self.run.clone();
                move |_, window, cx| run(AppCommand::Exit, window, cx)
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(img(LOGO).size_5())
                    .when(!cfg!(target_os = "macos"), |bar| bar.child(self.menu_bar.clone())),
            )
            .when(!has_other_title, |bar| {
                bar.child(div().flex_1().min_w_0().px_4().text_sm().text_center().truncate().child(self.title.clone()))
            })
    }

    fn tool_bar(&self, cx: &App) -> impl IntoElement + use<> {
        let disk = self.application.read(cx).active_disk().map(|disk| disk.read(cx));
        let tool = |key: &'static str, icon: IconName, color: Option<u32>| {
            let icon = gpui_kit::component::Icon::new(icon);
            Button::new(key)
                .icon(match color {
                    Some(color) => icon.text_color(color_of(color)),
                    None => icon,
                })
                .ghost()
                .tooltip(tr(key))
                .accessibility_label(tr(key))
        };
        let app = |key, icon, color, command: AppCommand| {
            let run = self.run.clone();
            tool(key, icon, Some(color)).on_click(move |_, window, cx| run(command, window, cx)).into_any_element()
        };
        let on_disk = |key, icon, color: Option<u32>, command: DiskCommand| {
            let run = self.run_on_disk.clone();
            let is_enabled = disk.is_some_and(|disk| disk.can(command, cx));
            // A disabled button must look like it.
            tool(key, icon, color.filter(|_| is_enabled))
                .disabled(!is_enabled)
                .on_click(move |_, window, cx| run(command, window, cx))
                .into_any_element()
        };
        let line = || div().h_5().mx_1().child(Separator::vertical()).into_any_element();
        h_flex().id("tools").flex_none().px_2().py_1().gap_0p5().border_b_1().border_color(cx.theme().border).children(
            [
                app("NewDiskTitle", IconName::Plus, GREEN, AppCommand::NewDisk),
                app("OpenDisk", IconName::FolderOpen, ORANGE, AppCommand::OpenDisk),
                on_disk("DiskProperties", IconName::HardDrive, Some(BLUE), DiskCommand::ShowDiskProperties),
                line(),
                on_disk("AddFiles", IconName::FilePlus, Some(GREEN), DiskCommand::AddFiles),
                on_disk("CreateFolder", IconName::FolderPlus, Some(ORANGE), DiskCommand::CreateFolder),
                on_disk("ImportFolder", IconName::FolderInput, Some(ORANGE), DiskCommand::AddFolder),
                on_disk("Export", IconName::FolderOutput, Some(BLUE), DiskCommand::Export),
                line(),
                on_disk("Rename", IconName::PencilLine, None, DiskCommand::Rename),
                on_disk("SendToRecycleBin", IconName::Trash, None, DiskCommand::Recycle),
                on_disk("Delete", IconName::X, Some(RED), DiskCommand::Delete),
                line(),
                on_disk("Cut", IconName::Scissors, None, DiskCommand::Cut),
                on_disk("Copy", IconName::Copy, None, DiskCommand::Copy),
                on_disk("Paste", IconName::ClipboardPaste, None, DiskCommand::Paste),
                line(),
                on_disk("Search", IconName::Search, None, DiskCommand::Search),
            ],
        )
    }

    fn tabs(&self, cx: &App) -> impl IntoElement + use<> {
        let application = self.application.read(cx);
        let tabs = application.disks().iter().enumerate().map(|(position, disk)| {
            let disk = disk.read(cx);
            let path = disk.path().display().to_string();
            let closed = self.application.clone();
            Tab::new()
                .aria_label(disk.title().to_owned())
                .child(
                    h_flex()
                        .id("title")
                        .gap_2()
                        .child(super::icons::entry_icon(crate::entries::EntryIcon::Disk))
                        .child(div().max_w(px(200.)).truncate().child(disk.title().to_owned()))
                        .tooltip(move |window, cx| Tooltip::new(path.clone()).build(window, cx)),
                )
                .suffix(
                    div().pr_1().child(
                        Button::new(("close-tab", position))
                            .icon(IconName::X)
                            .ghost()
                            .xsmall()
                            .tooltip(tr("Close"))
                            .accessibility_label(tr("Close"))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                closed.update(cx, |application, cx| application.close(position, cx).detach());
                            }),
                    ),
                )
        });
        let activated = self.application.clone();
        TabBar::new("disks")
            .flex_none()
            .selected_index(application.active().unwrap_or_default())
            .on_click(move |position, _, cx| {
                activated.update(cx, |application, cx| application.activate(*position, cx));
            })
            .children(tabs.collect::<Vec<_>>())
    }

    fn welcome(&self, cx: &App) -> AnyElement {
        let button = |id: &'static str, key, command: AppCommand| {
            let run = self.run.clone();
            Button::new(id).label(tr(key)).on_click(move |_, window, cx| run(command, window, cx))
        };
        let recent = self.application.read(cx).settings(cx).recent_files.iter().enumerate().map(|(position, path)| {
            let (application, opened) = (self.application.clone(), path.clone());
            Button::new(("recent", position))
                .ghost()
                .small()
                .accessibility_label(path.display().to_string())
                .child(
                    h_flex()
                        .gap_2()
                        .child(super::icons::entry_icon(crate::entries::EntryIcon::Disk))
                        .child(div().max_w(px(480.)).truncate().child(path.display().to_string())),
                )
                .on_click(move |_, _, cx| {
                    application.update(cx, |application, cx| application.request([opened.clone()], cx).detach());
                })
        });
        v_flex()
            .id("welcome")
            .test_support()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .child(img(LOGO).size(px(128.)))
            .child(div().text_2xl().font_semibold().child(tr("WelcomeTitle")))
            .child(div().text_color(cx.theme().muted_foreground).child(tr("WelcomeText")))
            .child(
                h_flex()
                    .gap_3()
                    .child(button("welcome-new", "NewDiskTitle", AppCommand::NewDisk).primary())
                    .child(button("welcome-open", "OpenDisk", AppCommand::OpenDisk).outline()),
            )
            .child(v_flex().items_center().children(recent))
            .into_any_element()
    }

    fn log(&mut self, cx: &App) -> impl IntoElement + use<> {
        let log = self.application.read(cx).log().clone();
        let length = log.read(cx).entries().len();
        if self.log_length != length {
            self.log_length = length;
            self.log_scroll.scroll_to_item(length.saturating_sub(1), ScrollStrategy::Bottom);
        }
        let entries = uniform_list("log-entries", length, move |range, _, cx| {
            let entries = log.read(cx).entries();
            range
                .filter_map(|position| entries.get(position))
                .map(|entry| div().px_2().whitespace_nowrap().child(entry.clone()))
                .collect()
        })
        .track_scroll(&self.log_scroll)
        .size_full();
        div()
            .id("log")
            .flex_none()
            .h(px(150.))
            .py_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .font_family(cx.theme().mono_font_family.clone())
            .text_xs()
            .child(entries)
            .vertical_scrollbar(&self.log_scroll)
    }

    fn status_bar(&self, cx: &App) -> impl IntoElement + use<> {
        let application = self.application.read(cx);
        let bar = h_flex()
            .id("status")
            .flex_none()
            .h(px(28.))
            .px_3()
            .gap_3()
            .text_xs()
            .border_t_1()
            .border_color(cx.theme().border)
            .text_color(cx.theme().muted_foreground);
        if let Some(running) = application.operations().read(cx).running() {
            return bar
                .child(div().flex_1().truncate().child(running.description.clone()))
                .child(div().w(px(160.)).child(Progress::new("status-progress").value(running.percentage)))
                .child(cancel_button("status-cancel", application.operations()).xsmall());
        }
        let Some(disk) = application.active_disk() else {
            return bar;
        };
        let disk = disk.read(cx);
        bar.child(div().flex_1().truncate().child(SharedString::from(disk.status().to_owned())))
            .child(div().flex_none().child(SharedString::from(disk.space_status().to_owned())))
    }
}

/// Lets the main view be found by the path of a file.
fn open(application: &Entity<Application>, path: &Path, cx: &mut App) {
    application.update(cx, |application, cx| application.request([path.to_owned()], cx).detach());
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_log_visible = self.application.read(cx).is_log_visible();
        let content = match self.active_view().cloned() {
            Some(view) => {
                v_flex().size_full().child(self.tabs(cx)).child(div().flex_1().min_h_0().child(view)).into_any_element()
            }
            None => self.welcome(cx),
        };
        let mut root = v_flex()
            .id("main")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm();
        for command in AppCommand::ALL {
            root = command.listen(root, &self.run);
        }
        for command in DiskCommand::ALL {
            root = command.listen(root, &self.run_on_disk);
        }
        root.on_action(cx.listener(|this, action: &OpenRecent, _, cx| open(&this.application, &action.0, cx)))
            .on_action(cx.listener(|this, action: &ActivateDisk, _, cx| {
                this.application.update(cx, |application, cx| application.activate(action.0, cx));
            }))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| this.open_files(files, cx)))
            .child(self.title_bar(window))
            .child(self.tool_bar(cx))
            .child(div().flex_1().min_h_0().child(content))
            .when(is_log_visible, |root| root.child(self.log(cx)))
            .child(self.status_bar(cx))
    }
}
