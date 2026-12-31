//! What can be done with the application, without a window.

mod common;

use std::{cell::RefCell, fs, rc::Rc};

use common::{Desktop, DiskTest, FAST_ITERATIONS};
use fileboxer::{Compression, VirtualDisk};
use fileboxer_desktop::{
    application::Application,
    commands::{AppCommand, DiskCommand},
    dialogs::{Dialog, ErrorReportDialog, NewDiskDialog, NewDiskPage},
    texts::Language,
    unexpected::UnexpectedError,
};
use futures_channel::oneshot;
use gpui_kit::{AsyncApp, Entity, TestAppContext};

#[gpui_kit::test]
async fn opening_a_disk_shows_it_and_remembers_it(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    desktop.open_sample(cx).await;
    desktop.application.read_with(cx, |application, cx| {
        assert_eq!(application.title(cx), "Sample - FileBoxer");
        assert_eq!(application.settings(cx).recent_files, [desktop.disk_file()]);
    });
    desktop.open(&desktop.disk_file(), cx).await;
    let count = desktop.application.read_with(cx, |application, _| application.disks().len());
    assert_eq!(count, 1, "the same disk is not opened twice");
}

#[gpui_kit::test]
async fn a_missing_disk_is_forgotten(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    desktop.update_settings(|settings| settings.add_recent_file(&desktop.disk_file()), cx);
    desktop.open(&desktop.disk_file(), cx).await;
    assert_eq!(desktop.dialogs.errors(cx).len(), 1);
    assert!(desktop.application.read_with(cx, |application, cx| application.settings(cx).recent_files.is_empty()));
}

#[gpui_kit::test]
async fn a_file_that_is_not_a_disk_shows_an_error(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    desktop.open(&desktop.create_host_file("fake.fbox", "host"), cx).await;
    assert_eq!(desktop.dialogs.errors(cx), ["The file is not a FileBoxer file."]);
    assert!(desktop.application.read_with(cx, |application, _| application.active_disk().is_none()));
}

#[gpui_kit::test]
async fn the_password_is_asked_until_it_is_right(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let file = desktop.create_disk_file("sample.fbox", Some("secret"));
    let first_error = Rc::new(RefCell::new(String::new()));
    let error = first_error.clone();
    desktop.dialogs.answer(move |dialog, mut cx| {
        let error = error.clone();
        async move {
            let Dialog::Password(dialog) = dialog else { return };
            for password in ["wrong", "secret"] {
                let accept = dialog.update(&mut cx, |dialog, cx| {
                    dialog.password = password.into();
                    dialog.accept(cx)
                });
                accept.await;
                if password == "wrong" {
                    error.replace(dialog.read_with(&cx, |dialog, _| dialog.error.clone()));
                }
            }
        }
    });
    desktop.open(&file, cx).await;
    assert_eq!(*first_error.borrow(), "The password is wrong.");
    assert!(desktop.disk(cx).names(cx).contains(&"notes.txt".into()));
}

#[gpui_kit::test]
async fn cancelling_the_password_opens_nothing(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    desktop.open(&desktop.create_disk_file("sample.fbox", Some("secret")), cx).await;
    assert!(desktop.application.read_with(cx, |application, _| application.disks().is_empty()));
    assert!(desktop.dialogs.errors(cx).is_empty());
}

#[gpui_kit::test]
async fn closing_activates_a_neighbour(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    for name in ["a.fbox", "b.fbox", "c.fbox"] {
        desktop.open(&desktop.create_disk_file(name, None), cx).await;
    }
    desktop.application.update(cx, |application, cx| application.activate(1, cx));
    desktop.run(AppCommand::CloseDisk, cx).await;
    assert_eq!(desktop.disk(cx).read_with(cx, |disk, _| disk.title().to_owned()), "c");
    desktop.run(AppCommand::CloseAll, cx).await;
    desktop.application.read_with(cx, |application, _| {
        assert!(application.active_disk().is_none());
        assert!(!application.can(AppCommand::CloseDisk));
    });
}

async fn next(wizard: &Entity<NewDiskDialog>, change: impl FnOnce(&mut NewDiskDialog), cx: &mut AsyncApp) -> String {
    let accept = wizard.update(cx, |wizard, cx| {
        change(wizard);
        wizard.accept(cx)
    });
    accept.await;
    wizard.read_with(cx, |wizard, _| wizard.error.clone())
}

#[gpui_kit::test]
async fn creating_a_disk_step_by_step(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let file = desktop.disk_file();
    desktop.dialogs.answer(move |dialog, mut cx| {
        let file = file.display().to_string();
        async move {
            let (Dialog::NewDisk(wizard), cx) = (dialog, &mut cx) else { return };
            let start = |wizard: &mut NewDiskDialog| wizard.key_derivation_iterations = FAST_ITERATIONS;
            assert_eq!(next(&wizard, start, cx).await, "Choose where to save the virtual disk.");
            let locate = |wizard: &mut NewDiskDialog| {
                wizard.location = file;
                wizard.label = "Mine".into();
            };
            assert_eq!(next(&wizard, locate, cx).await, "");
            let protect = |wizard: &mut NewDiskDialog| {
                wizard.is_encrypted = true;
                wizard.password = "a".into();
            };
            assert_eq!(next(&wizard, protect, cx).await, "The passwords are not the same.");
            assert_eq!(next(&wizard, |wizard| wizard.confirmation = "a".into(), cx).await, "");
            let limit = |wizard: &mut NewDiskDialog| {
                wizard.maximum_size = None;
                wizard.custom_size = "nothing".into();
            };
            let error = "Write a valid size, such as 500 MB. The minimum is 64 KB.";
            assert_eq!(next(&wizard, limit, cx).await, error);
            assert_eq!(next(&wizard, |wizard| wizard.custom_size = "50 MB".into(), cx).await, "");
            assert_eq!(wizard.read_with(cx, |wizard, _| wizard.page), NewDiskPage::Finished);
        }
    });
    desktop.run(AppCommand::NewDisk, cx).await;
    let info = desktop.disk(cx).read_with(cx, |disk, _| disk.disk().info()).unwrap();
    assert_eq!((info.label.as_str(), info.is_encrypted()), ("Mine", true));
    assert_eq!((info.maximum_length, info.compression), (50 << 20, Compression::Zstandard));
}

#[gpui_kit::test]
async fn replacing_a_disk_needs_an_answer(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    desktop.update_settings(|settings| settings.advanced_mode = true, cx);
    let existing = desktop.create_host_file("old.fbox", "host");
    for accepts in [false, true] {
        let location = existing.display().to_string();
        desktop.dialogs.answer(move |dialog, mut cx| {
            let location = location.clone();
            async move {
                match dialog {
                    Dialog::NewDisk(form) => {
                        next(&form, |form| form.location = location, &mut cx).await;
                    }
                    Dialog::Message(message) if accepts => message.update(&mut cx, |message, cx| message.accept(cx)),
                    _ => {}
                }
            }
        });
        desktop.run(AppCommand::NewDisk, cx).await;
        assert_eq!(desktop.application.read_with(cx, |application, _| application.disks().len()), usize::from(accepts));
        // Windows does not let anybody read a disk that is open.
        if !accepts {
            assert_eq!(fs::read(&existing).unwrap(), b"host");
        }
    }
}

#[gpui_kit::test]
async fn backing_up_and_restoring(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let (backup, restored) = (desktop.path("copy.fbak"), desktop.path("restored.fbox"));
    desktop.dialogs.choose(desktop.create_disk_file("sample.fbox", None));
    desktop.dialogs.choose(&backup);
    desktop.run(AppCommand::BackUpFile, cx).await;
    assert!(backup.exists());
    desktop.dialogs.choose(&backup);
    desktop.dialogs.choose(&restored);
    desktop.run(AppCommand::RestoreBackup, cx).await;
    assert!(desktop.dialogs.errors(cx).is_empty());
    let disk = desktop.disk(cx);
    assert_eq!(disk.read_with(cx, |disk, _| disk.path().to_owned()), restored);
    assert!(disk.names(cx).contains(&"notes.txt".into()));
}

#[gpui_kit::test]
async fn an_open_disk_is_never_overwritten_by_a_backup(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    let backup = desktop.path("copy.fbak");
    desktop.dialogs.choose(&backup);
    disk.run(DiskCommand::BackUp, cx).await;
    desktop.dialogs.choose(&backup);
    desktop.dialogs.choose(desktop.disk_file());
    desktop.run(AppCommand::RestoreBackup, cx).await;
    assert_eq!(desktop.dialogs.errors(cx), ["That virtual disk is open. Close it first."]);
}

#[gpui_kit::test]
async fn options_are_applied(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let disk = desktop.open_sample(cx).await;
    assert!(!disk.names(cx).contains(&"secret.txt".into()));
    desktop.dialogs.answer(async |dialog, mut cx| {
        if let Dialog::Options(options) = dialog {
            let accept = options.update(&mut cx, |options, cx| {
                options.settings.show_hidden = true;
                options.settings.debug_mode = true;
                options.settings.language = Some(Language::Spanish);
                options.is_associated = true;
                options.accept(cx)
            });
            accept.await;
        }
    });
    desktop.run(AppCommand::ShowOptions, cx).await;
    cx.run_until_parked();
    assert!(disk.names(cx).contains(&"secret.txt".into()));
    assert!(desktop.application.read_with(cx, |application, _| application.is_log_visible()));
    assert!(desktop.association.0.get());
    assert_eq!(disk.read_with(cx, |disk, _| disk.status().to_owned()), "3 archivo(s), 2 carpeta(s)");
}

#[gpui_kit::test]
async fn the_log_is_saved_on_exit_when_wanted(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    desktop.update_settings(
        |settings| {
            settings.debug_mode = true;
            settings.save_log_on_exit = true;
        },
        cx,
    );
    desktop.open_sample(cx).await;
    desktop.application.update(cx, Application::shut_down).await;
    let logs: Vec<_> = fs::read_dir(desktop.path("logs")).unwrap().collect();
    assert_eq!(logs.len(), 1);
    let log = fs::read_to_string(logs[0].as_ref().unwrap().path()).unwrap();
    assert!(log.contains(&desktop.disk_file().display().to_string()));
    VirtualDisk::open(desktop.disk_file(), None).expect("the disk was closed");
}

#[gpui_kit::test]
async fn unexpected_errors_can_be_saved_as_a_report(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    desktop.dialogs.answer(async |dialog, mut cx| {
        if let Dialog::ErrorReport(report) = dialog {
            report.update(&mut cx, |report, cx| {
                report.comments = "I pressed a button".into();
                report.save(cx);
                report.do_not_ask_again = true;
            });
        }
    });
    let error = UnexpectedError { message: "Broken".into(), details: "Broken somewhere".into() };
    ErrorReportDialog::offer(error.clone(), &desktop.services, &mut cx.to_async()).await;
    let Dialog::ErrorReport(report) = desktop.dialogs.shown.borrow()[0].clone() else { panic!("another dialog") };
    let path = report.read_with(cx, |report, _| report.saved_path.clone()).unwrap();
    let content = fs::read_to_string(path).unwrap();
    assert!(content.contains("I pressed a button") && content.contains("Broken somewhere"));
    ErrorReportDialog::offer(error, &desktop.services, &mut cx.to_async()).await;
    assert_eq!(desktop.dialogs.shown.borrow().len(), 1, "the user asked not to see it again");
}

#[gpui_kit::test]
async fn disks_open_one_at_a_time(cx: &mut TestAppContext) {
    let desktop = Desktop::new(cx);
    let first = desktop.create_disk_file("a.fbox", Some("secret"));
    let others = [desktop.create_disk_file("b.fbox", None), desktop.create_disk_file("c.fbox", None)];
    let (sender, receiver) = oneshot::channel::<()>();
    let receiver = Rc::new(RefCell::new(Some(receiver)));
    desktop.dialogs.answer(move |_, _| {
        let receiver = receiver.borrow_mut().take();
        async move {
            if let Some(receiver) = receiver {
                let _ = receiver.await;
            }
        }
    });
    let count = |cx: &TestAppContext| desktop.application.read_with(cx, |application, _| application.disks().len());
    let opening = desktop.application.update(cx, |application, cx| application.request([first, others[0].clone()], cx));
    desktop.application.update(cx, |application, cx| application.request([others[1].clone()], cx)).await;
    cx.run_until_parked();
    assert_eq!(count(cx), 0, "the others wait for the password of the first");
    sender.send(()).unwrap();
    opening.await;
    assert_eq!(count(cx), 2);
}
