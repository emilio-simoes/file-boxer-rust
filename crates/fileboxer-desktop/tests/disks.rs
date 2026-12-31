//! What can be done with an open disk, without a window.

mod common;

use std::{fs, slice};

use common::{Desktop, DiskTest};
use fileboxer::{Attributes, DiskPath, EntryKind, Monitor, PatternType, VirtualDisk};
use fileboxer_desktop::{
    application::Application,
    commands::DiskCommand,
    dialogs::{ChangePasswordDialog, Dialog, MessageKind},
    disk::{DiskModel, Location, SortColumn},
    operations::Operations,
    search::Comparison,
};
use futures_util::poll;
use gpui_kit::{AppContext as _, Entity, TestAppContext};

fn path(text: &str) -> DiskPath {
    DiskPath::parse(text).unwrap()
}

async fn open_second(desktop: &Desktop, cx: &TestAppContext) -> Entity<DiskModel> {
    desktop.open(&desktop.create_disk_file("second.fbox", None), cx).await;
    desktop.disk(cx)
}

fn position(disk: &Entity<DiskModel>, name: &str, cx: &TestAppContext) -> usize {
    disk.names(cx).iter().position(|item| item == name).unwrap()
}

async fn end_rename(disk: &Entity<DiskModel>, name: &str, cx: &mut TestAppContext) {
    disk.run(DiskCommand::Rename, cx).await;
    let end = disk.update(cx, |disk, cx| {
        disk.write_name(name.into());
        disk.end_rename(true, cx)
    });
    end.await;
}

#[gpui_kit::test]
async fn navigation_has_a_history(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    assert!(!disk.can(DiskCommand::GoUp, cx));
    let photos = position(&disk, "Photos", cx);
    disk.update(cx, |disk, cx| disk.open(photos, cx)).await;
    disk.go_to("/Photos/2024", cx).await;
    assert_eq!(disk.names(cx), ["snow.png"]);
    disk.run(DiskCommand::GoBack, cx).await;
    assert_eq!(disk.address(cx), "/Photos");
    disk.run(DiskCommand::GoForward, cx).await;
    assert_eq!(disk.names(cx), ["snow.png"]);
    disk.run(DiskCommand::GoUp, cx).await;
    disk.run(DiskCommand::GoUp, cx).await;
    assert_eq!(disk.address(cx), "/");
    assert!(!disk.can(DiskCommand::GoForward, cx));
}

#[gpui_kit::test]
async fn an_address_that_does_not_exist_shows_an_error(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    disk.go_to("/nowhere", cx).await;
    assert_eq!(desktop.dialogs.errors(cx).len(), 1);
    assert_eq!(disk.address(cx), "/");
}

#[gpui_kit::test]
async fn the_address_of_a_file_selects_it(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    disk.go_to("/Photos/beach.jpg", cx).await;
    assert_eq!(disk.selected(cx), ["beach.jpg"]);
}

#[gpui_kit::test]
async fn the_tree_shows_where_the_user_is(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    let tree = |cx: &TestAppContext| {
        disk.read_with(cx, |disk, _| disk.tree().rows().iter().map(|row| row.path.to_string()).collect::<Vec<_>>())
    };
    assert_eq!(tree(cx), ["/", "/Music", "/Photos"]);
    disk.go_to("/Photos/2024", cx).await;
    assert_eq!(tree(cx), ["/", "/Music", "/Photos", "/Photos/2024"]);
    disk.update(cx, |disk, cx| disk.set_expanded(&path("/Photos"), false, cx));
    assert_eq!(tree(cx), ["/", "/Music", "/Photos"]);
    disk.update(cx, |disk, cx| disk.navigate(Location::RecycleBin, cx));
    assert!(!disk.can(DiskCommand::AddFiles, cx));
    disk.run(DiskCommand::GoUp, cx).await;
    assert_eq!(disk.address(cx), "/");
}

#[gpui_kit::test]
async fn going_back_to_a_deleted_folder_shows_the_nearest_one(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    disk.go_to("/Photos/2024", cx).await;
    disk.go_to("/", cx).await;
    disk.read_with(cx, |disk, _| disk.disk().files().delete_with("/Photos/2024", true, false)).unwrap();
    disk.run(DiskCommand::GoBack, cx).await;
    assert_eq!(disk.address(cx), "/Photos");
    assert!(desktop.dialogs.errors(cx).is_empty());
}

#[gpui_kit::test]
async fn sorting_keeps_directories_first_and_the_selection(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    disk.select(&["notes.txt"], cx);
    disk.update(cx, |disk, cx| disk.sort(SortColumn::Size, cx));
    assert_eq!(disk.names(cx), ["Music", "Photos", "notes.txt", "song.mp3"]);
    disk.update(cx, |disk, cx| disk.sort(SortColumn::Size, cx));
    assert_eq!(disk.names(cx), ["Music", "Photos", "song.mp3", "notes.txt"]);
    assert_eq!(disk.selected(cx), ["notes.txt"]);
}

#[gpui_kit::test]
async fn importing_asks_before_replacing(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    let source = desktop.create_host_file("notes.txt", "new");
    desktop.dialogs.choose(&source);
    disk.run(DiskCommand::AddFiles, cx).await;
    assert_eq!(disk.text("/notes.txt", cx), "Remember the milk");
    desktop.dialogs.answer_yes();
    DiskModel::import(&disk, vec![source], DiskPath::root(), &mut cx.to_async()).await;
    assert_eq!(disk.text("/notes.txt", cx), "new");
}

#[gpui_kit::test]
async fn exporting_a_folder(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    let target = desktop.path("out");
    fs::create_dir(&target).unwrap();
    disk.select(&["Photos", "notes.txt"], cx);
    desktop.dialogs.choose(&target);
    disk.run(DiskCommand::Export, cx).await;
    assert!(target.join("Photos/2024/snow.png").exists());
    assert!(target.join("notes.txt").exists());
}

#[gpui_kit::test]
async fn creating_and_renaming(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    desktop.dialogs.answer(async |dialog, mut cx| {
        if let Dialog::Input(input) = dialog {
            input.update(&mut cx, |input, cx| {
                input.value = "Work".into();
                input.accept(cx);
            });
        }
    });
    disk.run(DiskCommand::CreateFolder, cx).await;
    assert_eq!(disk.selected(cx), ["Work"]);
    end_rename(&disk, "Job", cx).await;
    assert_eq!(disk.selected(cx), ["Job"]);
    assert!(!disk.names(cx).contains(&"Work".into()));
    end_rename(&disk, "Music", cx).await;
    assert!(desktop.dialogs.errors(cx)[0].contains("already exists"));
    assert!(disk.names(cx).contains(&"Job".into()));
}

#[gpui_kit::test]
async fn recycling_and_restoring(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    desktop.dialogs.answer_yes();
    disk.select(&["notes.txt", "Photos"], cx);
    disk.run(DiskCommand::Recycle, cx).await;
    assert_eq!(disk.names(cx), ["Music", "song.mp3"]);
    disk.read_with(cx, |disk, _| disk.disk().files().write("/notes.txt", &b"another"[..]).map(drop)).unwrap();
    disk.go_to("recycle bin", cx).await;
    assert_eq!(disk.names(cx).len(), 2);
    disk.run(DiskCommand::SelectAll, cx).await;
    disk.run(DiskCommand::Restore, cx).await;
    assert!(disk.names(cx).is_empty());
    disk.run(DiskCommand::GoUp, cx).await;
    assert_eq!(disk.names(cx), ["Music", "Photos", "notes (2).txt", "notes.txt", "song.mp3"]);
    assert_eq!(disk.text("/notes.txt", cx), "another");
}

#[gpui_kit::test]
async fn deleting_only_happens_after_confirming(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    disk.select(&["notes.txt"], cx);
    disk.run(DiskCommand::Delete, cx).await;
    assert!(disk.exists("/notes.txt", cx));
    let read_only = Attributes { read_only: true, hidden: false };
    disk.read_with(cx, |disk, _| disk.disk().files().set_attributes("/notes.txt", read_only)).unwrap();
    let questions = desktop.dialogs.shown.borrow().len();
    desktop.dialogs.answer_yes();
    disk.run(DiskCommand::Delete, cx).await;
    assert!(!disk.names(cx).contains(&"notes.txt".into()));
    assert_eq!(desktop.dialogs.shown.borrow().len(), questions + 2, "read-only files need a second answer");
}

#[gpui_kit::test]
async fn cutting_copying_and_pasting(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    assert!(!disk.can(DiskCommand::Paste, cx));
    disk.select(&["notes.txt"], cx);
    disk.run(DiskCommand::Copy, cx).await;
    disk.run(DiskCommand::Paste, cx).await;
    assert!(disk.exists("/notes (2).txt", cx));
    disk.select(&["notes.txt"], cx);
    disk.run(DiskCommand::Cut, cx).await;
    disk.go_to("/Music", cx).await;
    disk.run(DiskCommand::Paste, cx).await;
    assert_eq!(disk.names(cx), ["notes.txt"]);
    assert!(!disk.exists("/notes.txt", cx));
    assert!(!disk.can(DiskCommand::Paste, cx), "what was cut can only be pasted once");
}

#[gpui_kit::test]
async fn moving_between_disks(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let first = desktop.open_sample(cx).await;
    let second = open_second(&desktop, cx).await;
    let attributes = Attributes { read_only: true, hidden: true };
    let original = first.read_with(cx, |disk, _| {
        let files = disk.disk().files();
        files.write("/Album/one.txt", &b"1"[..]).unwrap();
        files.set_attributes("/Album/one.txt", attributes).unwrap();
        files.entry("/Album/one.txt").unwrap()
    });
    let paths = vec![path("/Album")];
    assert!(DiskModel::transfer(&second, &first, paths, path("/Music"), true, &mut cx.to_async()).await);
    assert_eq!(second.text("/Music/Album/one.txt", cx), "1");
    let copy = second.read_with(cx, |disk, _| disk.disk().files().entry("/Music/Album/one.txt")).unwrap();
    assert_eq!((copy.attributes, copy.modified_on), (attributes, original.modified_on));
    assert!(!first.exists("/Album", cx));
}

#[gpui_kit::test]
async fn a_copy_between_disks_that_fails_changes_nothing(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let first = desktop.open_sample(cx).await;
    let second = open_second(&desktop, cx).await;
    first.read_with(cx, |disk, _| disk.disk().files().write("/a.txt", &b"a"[..]).map(drop)).unwrap();
    let paths = vec![path("/a.txt"), path("/notes.txt")];
    assert!(!DiskModel::transfer(&second, &first, paths, DiskPath::root(), true, &mut cx.to_async()).await);
    assert!(!second.exists("/a.txt", cx));
    assert!(first.exists("/a.txt", cx));
}

#[gpui_kit::test]
async fn closing_a_disk_empties_what_was_copied_from_it(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let first = desktop.open_sample(cx).await;
    let second = open_second(&desktop, cx).await;
    first.select(&["notes.txt"], cx);
    first.run(DiskCommand::Copy, cx).await;
    assert!(second.can(DiskCommand::Paste, cx));
    desktop.application.update(cx, |application, cx| application.close(0, cx)).await;
    assert!(!second.can(DiskCommand::Paste, cx));
}

#[gpui_kit::test]
async fn moving_to_a_chosen_folder(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    desktop.dialogs.answer(async |dialog, mut cx| {
        if let Dialog::SelectFolder(folder) = dialog {
            folder.update(&mut cx, |folder, cx| {
                folder.set_expanded(&path("/Photos"), true, cx);
                assert!(folder.tree.position(&path("/Photos/2024")).is_some());
                folder.select(path("/Photos/2024"), cx);
                folder.accept(cx);
            });
        }
    });
    disk.select(&["song.mp3"], cx);
    disk.run(DiskCommand::MoveTo, cx).await;
    assert!(disk.exists("/Photos/2024/song.mp3", cx));
    assert!(!disk.names(cx).contains(&"song.mp3".into()));
}

#[gpui_kit::test]
async fn changing_properties(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    desktop.dialogs.answer(async |dialog, mut cx| {
        if let Dialog::EntryProperties(properties) = dialog {
            properties.update(&mut cx, |properties, cx| {
                properties.name = "list.txt".into();
                properties.is_read_only = true;
                properties.accept(cx);
                assert_eq!(properties.error, "");
            });
        }
    });
    disk.select(&["notes.txt"], cx);
    disk.run(DiskCommand::ShowProperties, cx).await;
    assert!(disk.read_with(cx, |disk, _| disk.disk().files().entry("/list.txt")).unwrap().attributes.read_only);
    assert!(disk.names(cx).contains(&"list.txt".into()));
}

#[gpui_kit::test]
async fn searching(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    disk.run(DiskCommand::Search, cx).await;
    let search = disk.read_with(cx, |disk, _| disk.search().cloned()).unwrap();
    let find = |cx: &mut TestAppContext| search.update(cx, |search, cx| search.search(cx));
    search.update(cx, |search, _| search.pattern = "*.png".into());
    find(cx).await;
    assert_eq!(search.read_with(cx, |search, _| search.summary.clone()), "Results found: 1");
    search.update(cx, |search, cx| {
        search.select(0, cx);
        search.open_folder(cx);
    });
    assert_eq!((disk.address(cx), disk.selected(cx)), ("/Photos/2024".into(), vec!["snow.png".into()]));

    search.update(cx, |search, _| {
        search.pattern.clear();
        search.filter_by_size = true;
        search.size_comparison = Comparison::Between;
        search.sizes = ["2 KB".into(), "1 KB".into()];
    });
    find(cx).await;
    assert_ne!(search.read_with(cx, |search, _| search.error.clone()), "");
    search.update(cx, |search, _| search.sizes[1] = "1 MB".into());
    find(cx).await;
    let names =
        search.read_with(cx, |search, _| search.results.iter().map(|item| item.name().to_owned()).collect::<Vec<_>>());
    assert_eq!(names, ["beach.jpg"]);

    search.update(cx, |search, _| {
        search.pattern = "(".into();
        search.pattern_type = PatternType::Regex;
        search.kind = Some(EntryKind::File);
    });
    find(cx).await;
    assert_eq!(search.read_with(cx, |search, _| search.error.clone()), "The regular expression is not valid.");
    search.update(cx, |search, cx| search.close(cx));
    assert!(disk.read_with(cx, |disk, _| disk.search().is_none()));
}

#[gpui_kit::test]
async fn maintenance(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    desktop.dialogs.answer_yes();
    disk.run(DiskCommand::Verify, cx).await;
    let last = desktop.dialogs.shown.borrow().last().cloned();
    assert!(matches!(last, Some(Dialog::Message(message))
        if message.read_with(cx, |message, _| message.kind) == MessageKind::Information));
    disk.read_with(cx, |disk, _| disk.disk().files().delete("/song.mp3")).unwrap();
    disk.run(DiskCommand::Defragment, cx).await;
    assert!(fs::metadata(desktop.disk_file()).unwrap().len() < 1_000_000);
    disk.run(DiskCommand::Format, cx).await;
    assert!(disk.names(cx).is_empty());
    assert!(desktop.dialogs.errors(cx).is_empty());
}

#[gpui_kit::test]
async fn changing_the_password(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let file = desktop.create_disk_file("sample.fbox", Some("old"));
    desktop.dialogs.answer(async |dialog, mut cx| {
        if let Dialog::Password(password) = dialog {
            let accept = password.update(&mut cx, |password, cx| {
                password.password = "old".into();
                password.accept(cx)
            });
            accept.await;
        }
    });
    desktop.open(&file, cx).await;
    let disk = desktop.disk(cx).read_with(cx, |disk, _| disk.disk().clone());
    let change = cx.new(|_| ChangePasswordDialog::new(disk));
    let accept = change.update(cx, |change, cx| {
        change.current = "bad".into();
        change.new = "new".into();
        change.confirmation = "new".into();
        change.accept(cx)
    });
    accept.await;
    assert_eq!(change.read_with(cx, |change, _| change.error.clone()), "The password is wrong.");
    let accept = change.update(cx, |change, cx| {
        change.current = "old".into();
        change.accept(cx)
    });
    accept.await;
    assert!(change.read_with(cx, |change, _| change.is_accepted));
    cx.update(|_| drop(change));
    desktop.application.update(cx, Application::shut_down).await;
    cx.run_until_parked();
    assert!(VirtualDisk::open(&file, Some("new")).unwrap().files().exists("/notes.txt"));
}

#[gpui_kit::test]
async fn cancelling_an_operation_changes_nothing(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    let operations = disk.read_with(cx, |disk, _| disk.operations().clone());
    let target = disk.read_with(cx, |disk, _| disk.disk().clone());
    let write = move |monitor: &mut Monitor<'_>| {
        let transaction = target.begin_transaction()?;
        target.files().write("/new.txt", &b"x"[..])?;
        monitor.check()?;
        transaction.commit()
    };
    let mut async_cx = cx.to_async();
    let mut operation = Box::pin(Operations::run(&operations, "Waiting", write, &mut async_cx));
    assert!(poll!(operation.as_mut()).is_pending());
    assert!(operations.read_with(cx, |operations, _| operations.is_busy()));
    assert!(!disk.can(DiskCommand::Refresh, cx));
    operations.read_with(cx, |operations, _| operations.cancel());
    assert!(operation.await.is_none());
    assert!(!operations.read_with(cx, |operations, _| operations.is_busy()));
    assert!(desktop.dialogs.shown.borrow().is_empty());
    assert!(!disk.exists("/new.txt", cx));
}

#[gpui_kit::test]
async fn a_disk_that_cannot_be_changed_is_opened_to_read_it(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let file = desktop.create_disk_file("sample.fbox", None);
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();
    desktop.open(&file, cx).await;
    let disk = desktop.disk(cx);
    disk.select(&["notes.txt"], cx);
    assert!(disk.can(DiskCommand::Export, cx));
    assert!(!disk.can(DiskCommand::Rename, cx) && !disk.can(DiskCommand::Format, cx));
    let entry = slice::from_ref(&path("/notes.txt")).to_vec();
    assert!(!DiskModel::transfer(&disk, &disk, entry, path("/Music"), true, &mut cx.to_async()).await);
}
