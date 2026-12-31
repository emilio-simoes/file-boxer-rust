//! Uses the window as a person would, with the mouse and the keyboard.

mod common;

use std::rc::Rc;

use common::{Desktop, DiskTest};
use fileboxer::VirtualDisk;
use fileboxer_desktop::{
    commands::{self, ActivateDisk, AppCommand, DiskCommand, OpenRecent},
    dialogs::Dialog,
    disk::{DiskModel, SortColumn},
    settings::ViewMode,
    texts::Language,
    views::{MainView, WindowDialogs, apply_theme},
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, ExternalPaths, FileDropEvent, InputEvent as _, Modifiers,
    MouseButton, Pixels, Point, TestAppContext, Window, WindowBounds, WindowOptions,
    component::WindowExt as _,
    point, px, size,
    test::{ClickOptions, TestEventExt as _, TestQueryExt as _, TestWindowExt as _},
};

struct Screen {
    window: AnyWindowHandle,
    desktop: Desktop,
    disk: Entity<DiskModel>,
}

impl Screen {
    /// Shows the application with a disk.
    async fn new(cx: &mut TestAppContext) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            apply_theme(None, cx);
            commands::bind_keys(cx);
        });
        let desktop = Desktop::new(cx);
        let disk = desktop.open_sample(cx).await;
        let model = desktop.application.clone();
        let opening = cx.update(|cx| {
            let bounds = Bounds { origin: Point::default(), size: size(px(1000.), px(700.)) };
            let options =
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..WindowOptions::default() };
            gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| MainView::new(model, window, cx)))
        });
        cx.run_until_parked();
        let (window, _) = opening.await.unwrap();
        cx.update_window(window, |_, window, _| window.activate_window()).unwrap();
        let screen = Self { window, desktop, disk };
        screen.with(cx, |_, _| {});
        screen
    }

    /// Shows the application with a disk, and its real dialogs.
    async fn with_dialogs(cx: &mut TestAppContext) -> Self {
        let screen = Self::new(cx).await;
        let dialogs = Rc::new(WindowDialogs::default());
        dialogs.attach(screen.window);
        screen.desktop.dialogs.real.replace(Some(dialogs));
        screen
    }

    /// Uses the window, and waits until everything that it causes ends.
    fn with<R>(&self, cx: &mut TestAppContext, act: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let draw = |cx: &mut TestAppContext| {
            // The list is measured in the first frame, and drawn in the second.
            for _ in 0..2 {
                cx.run_until_parked();
                cx.update_window(self.window, |_, window, cx| window.render_frame(cx)).unwrap();
            }
        };
        draw(cx);
        let result = cx.update_window(self.window, |_, window, cx| act(window, cx)).unwrap();
        cx.run_until_parked();
        if cx.update_window(self.window, |_, _, _| {}).is_ok() {
            draw(cx);
        }
        result
    }

    fn click(&self, name: &str, cx: &mut TestAppContext) {
        self.with(cx, |window, cx| window.click(entry(name), cx));
    }

    fn click_with(&self, name: &str, modifiers: Modifiers, cx: &mut TestAppContext) {
        self.with(cx, |window, cx| {
            window.click_with_options(entry(name), ClickOptions::new().with_modifiers(modifiers), cx);
        });
    }

    fn press(&self, key: &str, cx: &mut TestAppContext) {
        let key = key.replace("secondary", if cfg!(target_os = "macos") { "cmd" } else { "ctrl" });
        self.with(cx, |window, cx| window.press(&key, cx));
    }

    fn write(&self, text: &str, cx: &mut TestAppContext) {
        self.with(cx, |window, cx| window.input(text, cx));
    }

    fn centre(&self, id: &str, cx: &mut TestAppContext) -> Point<Pixels> {
        self.with(cx, |window, _| window.find(id.to_owned()).bounds().center())
    }

    fn drag(&self, from: &str, to: &str, modifiers: Modifiers, cx: &mut TestAppContext) {
        self.with(cx, |window, cx| {
            window.change_modifiers(modifiers, cx);
            window.drag_to(entry(from), to.to_owned(), cx);
            window.change_modifiers(Modifiers::default(), cx);
        });
    }
}

/// The key that adds to the selection.
fn secondary() -> Modifiers {
    Modifiers { control: !cfg!(target_os = "macos"), platform: cfg!(target_os = "macos"), ..Modifiers::default() }
}

fn entry(name: &str) -> String {
    format!("entry:{name}")
}

#[gpui_kit::test]
async fn clicking_selects_and_double_clicking_opens(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("notes.txt", cx);
    screen.click_with("song.mp3", secondary(), cx);
    assert_eq!(screen.disk.selected(cx), ["notes.txt", "song.mp3"]);
    screen.click_with("Music", Modifiers::shift(), cx);
    assert_eq!(screen.disk.selected(cx).len(), 4);
    screen.with(cx, |window, cx| window.double_click(entry("Photos"), cx));
    assert_eq!(screen.disk.address(cx), "/Photos");
}

#[gpui_kit::test]
async fn pressing_the_empty_space_selects_nothing(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("notes.txt", cx);
    screen.with(cx, |window, cx| {
        let place = point(px(500.), px(600.));
        window.pointer_move(place, None, cx);
        window.pointer_down(place, MouseButton::Left, cx);
        window.pointer_up(place, MouseButton::Left, cx);
    });
    assert!(screen.disk.selected(cx).is_empty());
}

#[gpui_kit::test]
async fn the_keyboard_opens_goes_up_and_selects(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("Photos", cx);
    screen.press("enter", cx);
    assert_eq!(screen.disk.address(cx), "/Photos");
    screen.click("beach.jpg", cx);
    screen.press("backspace", cx);
    assert_eq!(screen.disk.address(cx), "/");
    screen.click("notes.txt", cx);
    screen.press("secondary-a", cx);
    assert_eq!(screen.disk.selected(cx).len(), 4);
    screen.press("home", cx);
    screen.press("down", cx);
    assert_eq!(screen.disk.selected(cx), ["Photos"]);
    screen.press("shift-down", cx);
    assert_eq!(screen.disk.selected(cx), ["Photos", "notes.txt"]);
    screen.press("alt-left", cx);
    assert_eq!(screen.disk.address(cx), "/Photos");
}

#[gpui_kit::test]
async fn the_arrows_follow_the_shape_of_the_list(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.desktop.update_settings(|settings| settings.view_mode = ViewMode::LargeIcons, cx);
    screen.click("Music", cx);
    screen.press("right", cx);
    assert_eq!(screen.disk.selected(cx), ["Photos"]);
    screen.desktop.update_settings(|settings| settings.view_mode = ViewMode::List, cx);
    screen.press("down", cx);
    assert_eq!(screen.disk.selected(cx), ["notes.txt"]);
}

#[gpui_kit::test]
async fn names_are_changed_in_the_list(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("notes.txt", cx);
    screen.press("f2", cx);
    // Only the name without the extension is selected, so writing replaces just that.
    screen.write("list", cx);
    screen.press("enter", cx);
    assert!(screen.disk.exists("/list.txt", cx) && !screen.disk.exists("/notes.txt", cx));

    screen.click("list.txt", cx);
    screen.press("f2", cx);
    screen.press("delete", cx);
    screen.press("escape", cx);
    assert!(screen.disk.exists("/list.txt", cx), "Delete edits the text and Escape discards it");
    assert!(screen.desktop.dialogs.shown.borrow().is_empty());

    screen.press("f2", cx);
    screen.write("other", cx);
    screen.click("song.mp3", cx);
    assert!(screen.disk.exists("/other.txt", cx), "Pressing another place accepts the name");
}

#[gpui_kit::test]
async fn delete_recycles_and_shift_deletes(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.desktop.dialogs.answer_yes();
    screen.click("notes.txt", cx);
    screen.press("delete", cx);
    let recycled =
        |cx: &TestAppContext| screen.disk.read_with(cx, |disk, _| disk.disk().recycle_bin().list().unwrap().len());
    assert!(!screen.disk.exists("/notes.txt", cx));
    assert_eq!(recycled(cx), 1);
    screen.click("song.mp3", cx);
    screen.press("shift-delete", cx);
    assert!(!screen.disk.exists("/song.mp3", cx));
    assert_eq!(recycled(cx), 1);
}

#[gpui_kit::test]
async fn keys_in_the_address_do_not_change_files(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("notes.txt", cx);
    screen.with(cx, |window, cx| window.click("address", cx));
    screen.press("secondary-a", cx);
    screen.press("delete", cx);
    assert!(screen.desktop.dialogs.shown.borrow().is_empty());
    screen.write("/Photos", cx);
    screen.press("enter", cx);
    assert!(screen.disk.names(cx).contains(&"beach.jpg".to_owned()));
}

#[gpui_kit::test]
async fn pressing_one_of_several_selected_entries_only_selects_it_when_released(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("notes.txt", cx);
    screen.click_with("song.mp3", secondary(), cx);
    let notes = screen.centre("entry:notes.txt", cx);
    screen.with(cx, |window, cx| {
        window.pointer_move(notes, None, cx);
        window.pointer_down(notes, MouseButton::Left, cx);
    });
    assert_eq!(screen.disk.selected(cx).len(), 2, "It could be the start of dragging both");
    screen.with(cx, |window, cx| window.pointer_up(notes, MouseButton::Left, cx));
    assert_eq!(screen.disk.selected(cx), ["notes.txt"]);
}

#[gpui_kit::test]
async fn dropping_entries_on_a_folder_moves_or_copies_them(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.drag("notes.txt", "entry:Photos", Modifiers::control(), cx);
    assert!(screen.disk.exists("/Photos/notes.txt", cx));
    assert!(screen.disk.exists("/notes.txt", cx), "Control copies");
    screen.drag("notes.txt", "tree:/Music", Modifiers::default(), cx);
    assert!(screen.disk.exists("/Music/notes.txt", cx));
    assert!(!screen.disk.exists("/notes.txt", cx));
}

#[gpui_kit::test]
async fn a_folder_cannot_be_dropped_inside_itself(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.with(cx, |window, cx| window.within("tree:/Photos").click("toggle", cx));
    for target in ["tree:/Photos", "tree:/Photos/2024"] {
        screen.drag("Photos", target, Modifiers::default(), cx);
    }
    assert!(screen.disk.exists("/Photos/2024", cx) && !screen.disk.exists("/Photos/Photos", cx));
    assert!(screen.desktop.dialogs.shown.borrow().is_empty());
}

#[gpui_kit::test]
async fn dropping_files_of_the_computer_adds_them(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    let file = screen.desktop.create_host_file("dropped.txt", "x");
    let position = screen.centre("entry:Music", cx);
    screen.with(cx, |window, cx| {
        let paths = ExternalPaths([file].into_iter().collect());
        for event in [
            FileDropEvent::Entered { position, paths },
            FileDropEvent::Pending { position },
            FileDropEvent::Submit { position },
        ] {
            window.dispatch_event(event.to_platform_input(), cx);
            window.render_frame(cx);
        }
    });
    assert!(screen.disk.exists("/Music/dropped.txt", cx));
}

#[gpui_kit::test]
async fn the_menus_open_recent_files_and_change_disks(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    let count =
        |cx: &TestAppContext| screen.desktop.application.read_with(cx, |application, _| application.disks().len());
    let file = screen.desktop.create_disk_file("b.fbox", None);
    screen.desktop.open(&file, cx).await;
    screen.with(cx, |window, cx| window.dispatch_action(AppCommand::CloseDisk.action(), cx));
    assert_eq!(count(cx), 1);
    screen.with(cx, |window, cx| window.dispatch_action(Box::new(OpenRecent(file.clone())), cx));
    assert_eq!(count(cx), 2);
    screen.with(cx, |window, cx| window.dispatch_action(Box::new(ActivateDisk(0)), cx));
    assert_eq!(screen.desktop.disk(cx), screen.disk);
    screen.with(cx, |window, cx| window.dispatch_action(AppCommand::CloseAll.action(), cx));
    screen.with(cx, |window, _| assert!(window.try_find("welcome").is_some()));
}

#[gpui_kit::test]
async fn the_menu_of_the_entries_acts_on_them(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.with(cx, |window, cx| window.right_click(entry("notes.txt"), cx));
    assert_eq!(screen.disk.selected(cx), ["notes.txt"]);
    screen.with(cx, |window, cx| {
        // The other one is in the tools.
        let position = window.find_all_by_label("Copy").last().unwrap().bounds().center();
        window.pointer_move(position, None, cx);
        window.pointer_down(position, MouseButton::Left, cx);
        window.pointer_up(position, MouseButton::Left, cx);
    });
    assert!(screen.disk.can(DiskCommand::Paste, cx));
}

#[gpui_kit::test]
async fn columns_sort_when_pressed_and_change_their_size(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.with(cx, |window, cx| window.click(("column", 1usize), cx));
    assert_eq!(screen.disk.read_with(cx, |disk, _| disk.sorting()), (SortColumn::Size, false));
    let width =
        |cx: &mut TestAppContext| screen.with(cx, |window, _| window.find(("column", 1usize)).bounds().size.width);
    let before = width(cx);
    screen.with(cx, |window, cx| {
        let border = window.find(("border", 0usize)).bounds().center();
        window.drag(border, border - point(px(50.), px(0.)), cx);
    });
    let change = width(cx) - before;
    assert!((px(45.)..px(55.)).contains(&change), "It changed {change:?}");
    assert_eq!(
        screen.disk.read_with(cx, |disk, _| disk.sorting()),
        (SortColumn::Size, false),
        "Dragging does not sort"
    );
}

#[gpui_kit::test]
async fn changing_tabs_keeps_each_disk_in_its_place(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("notes.txt", cx);
    screen.desktop.open(&screen.desktop.create_disk_file("b.fbox", None), cx).await;
    let second = screen.desktop.disk(cx);
    second.go_to("/Photos", cx).await;
    screen.with(cx, |window, _| assert!(window.try_find(entry("beach.jpg")).is_some()));
    screen.with(cx, |window, cx| window.dispatch_action(Box::new(ActivateDisk(0)), cx));
    screen.with(cx, |window, _| assert_eq!(window.find(entry("notes.txt")).selected(), Some(true)));
    assert_eq!(second.address(cx), "/Photos");
}

#[gpui_kit::test]
async fn a_large_folder_only_draws_visible_entries(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.disk.read_with(cx, |disk, _| {
        let transaction = disk.disk().begin_transaction().unwrap();
        for number in 0..3000 {
            disk.disk().files().write(format!("/Music/{number}.txt"), &b"x"[..]).unwrap();
        }
        transaction.commit().unwrap();
    });
    screen.disk.go_to("/Music", cx).await;
    let drawn = |cx: &mut TestAppContext| {
        screen.with(cx, |window, _| window.find_all_by_role(gpui_kit::Role::ListBoxOption).len())
    };
    assert!((5..200).contains(&drawn(cx)));
    screen.press("end", cx);
    assert!((5..200).contains(&drawn(cx)));
    let last = screen.disk.selected(cx).remove(0);
    screen.with(cx, |window, _| assert!(window.find(entry(&last)).visible(), "The selected entry is visible"));
}

#[gpui_kit::test]
async fn closing_the_window_saves_its_size_and_closes_the_disks(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    cx.simulate_window_resize(screen.window, size(px(900.), px(700.)));
    screen.with(cx, |window, cx| window.dispatch_action(AppCommand::Exit.action(), cx));
    cx.run_until_parked();
    assert!(cx.update_window(screen.window, |_, _, _| {}).is_err(), "The window is still open");
    let width = screen.desktop.services.settings.read_with(cx, |settings, _| settings.current().window_width);
    assert!((width - 900.0).abs() < 1.0, "{width}");
    let Screen { desktop, disk, .. } = screen;
    drop(disk);
    cx.update(|_| {});
    let disk = VirtualDisk::open(desktop.disk_file(), None).unwrap();
    assert!(disk.files().exists("/notes.txt"));
}

#[gpui_kit::test]
async fn a_disk_is_created_with_the_keyboard(cx: &mut TestAppContext) {
    let screen = Screen::with_dialogs(cx).await;
    screen.press("secondary-n", cx);
    let path = screen.desktop.path("new.fbox");
    screen.press("secondary-a", cx);
    screen.write(path.to_str().unwrap(), cx);
    // Location, security, options and the end.
    for _ in 0..4 {
        screen.press("enter", cx);
    }
    screen.with(cx, |window, cx| assert!(!window.has_active_dialog(cx)));
    assert_eq!(screen.desktop.disk(cx).read_with(cx, |disk, _| disk.path().to_owned()), path);
}

#[gpui_kit::test]
async fn enter_does_not_accept_what_has_no_way_back(cx: &mut TestAppContext) {
    let screen = Screen::with_dialogs(cx).await;
    screen.click("notes.txt", cx);
    screen.press("shift-delete", cx);
    screen.with(cx, |window, cx| assert!(window.has_active_dialog(cx)));
    screen.press("delete", cx);
    screen.press("enter", cx);
    screen.with(cx, |window, cx| assert!(!window.has_active_dialog(cx)));
    assert!(screen.disk.exists("/notes.txt", cx));

    screen.press("shift-delete", cx);
    screen.with(cx, |window, cx| window.click("accept", cx));
    assert!(!screen.disk.exists("/notes.txt", cx));
}

#[gpui_kit::test]
async fn escape_closes_a_dialog_and_the_list_has_the_keyboard_again(cx: &mut TestAppContext) {
    let screen = Screen::with_dialogs(cx).await;
    screen.click("notes.txt", cx);
    screen.press("secondary-p", cx);
    screen.write("changed", cx);
    screen.press("escape", cx);
    screen.with(cx, |window, cx| assert!(!window.has_active_dialog(cx)));
    assert!(screen.disk.exists("/notes.txt", cx));
    screen.press("down", cx);
    assert_eq!(screen.disk.selected(cx), ["song.mp3"]);
}

#[gpui_kit::test]
async fn the_search_shows_the_folder_of_a_result(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    screen.click("notes.txt", cx);
    screen.press("secondary-f", cx);
    screen.write("snow*", cx);
    screen.press("enter", cx);
    screen.with(cx, |window, cx| window.double_click(("result", 0usize), cx));
    assert_eq!((screen.disk.address(cx), screen.disk.selected(cx)), ("/Photos/2024".into(), vec!["snow.png".into()]));
    screen.with(cx, |window, cx| window.click("close-search", cx));
    assert!(screen.disk.read_with(cx, |disk, _| disk.search().is_none()));
}

#[gpui_kit::test]
async fn an_open_window_changes_language(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    let count = |label: &'static str, cx: &mut TestAppContext| {
        screen.with(cx, |window, _| window.find_all_by_label(label).len())
    };
    assert!(count("Rename", cx) > 0 && count("Mudar o nome", cx) == 0);
    screen.desktop.dialogs.answer(|dialog, mut cx| async move {
        if let Dialog::Options(options) = dialog {
            let accept = options.update(&mut cx, |options, cx| {
                options.settings.language = Some(Language::Portuguese);
                options.accept(cx)
            });
            accept.await;
        }
    });
    screen.with(cx, |window, cx| window.dispatch_action(AppCommand::ShowOptions.action(), cx));
    assert!(count("Rename", cx) == 0 && count("Mudar o nome", cx) > 0);
}

#[cfg(not(target_os = "macos"))]
#[gpui_kit::test]
async fn the_menus_work_with_the_keyboard(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    // The first entry of the second menu that can be used is the one that selects everything.
    for key in ["f10", "right", "down", "down", "enter"] {
        screen.press(key, cx);
    }
    assert_eq!(screen.disk.selected(cx).len(), 4);
}

#[cfg(not(target_os = "macos"))]
#[gpui_kit::test]
async fn alt_and_a_letter_open_a_menu(cx: &mut TestAppContext) {
    let screen = Screen::new(cx).await;
    for key in ["alt-e", "down", "enter"] {
        screen.press(key, cx);
    }
    assert_eq!(screen.disk.selected(cx).len(), 4);

    // The first letters of an entry choose it.
    screen.disk.select(&[], cx);
    for key in ["alt-e", "s", "e", "l", "enter"] {
        screen.press(key, cx);
    }
    assert_eq!(screen.disk.selected(cx).len(), 4);

    // The letters are those of the language, and count the menus that are not there.
    screen.desktop.update_settings(|settings| settings.language = Some(Language::Portuguese), cx);
    let shows_about = |cx: &mut TestAppContext| {
        screen.with(cx, |window, _| !window.find_all_by_label("Sobre o FileBoxer").is_empty())
    };
    screen.press("alt-h", cx);
    assert!(!shows_about(cx));
    screen.press("alt-a", cx);
    assert!(shows_about(cx));
}
