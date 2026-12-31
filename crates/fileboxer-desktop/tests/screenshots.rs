//! Draws every view, which fails if one is wrong. The images are only saved when `FILEBOXER_SCREENSHOTS` has a folder.
//!
//! It needs a graphics card, or a program that does its work, and the headless renderer of GPUI, which does not exist on
//! Windows.

#[cfg(windows)]
fn main() {}

#[cfg(not(windows))]
mod common;

#[cfg(not(windows))]
fn main() {
    screenshots::run();
}

#[cfg(not(windows))]
mod screenshots {
    use std::{path::PathBuf, rc::Rc, sync::Arc};

    use fileboxer::DiskPath;
    use fileboxer_desktop::{
        application::Application,
        commands::DiskCommand,
        dialogs::{
            AboutDialog, ChangePasswordDialog, Dialog, DiskPropertiesDialog, EntryPropertiesDialog, ErrorReportDialog,
            InputDialog, MessageDialog, MessageKind, NewDiskDialog, OptionsDialog, PasswordDialog, SelectFolderDialog,
        },
        disk::DiskModel,
        services::Dialogs as _,
        settings::{Settings, ViewMode},
        texts::{Language, set_language},
        unexpected::UnexpectedError,
        views::{Assets, MainView, WindowDialogs, apply_theme},
    };
    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, Bounds, Entity, HeadlessAppContext, WindowBounds, WindowOptions,
        component::{Theme, ThemeMode, WindowExt as _},
        platform, px, size,
    };

    use crate::common::{Desktop, create_disk_file};

    struct Screen {
        cx: HeadlessAppContext,
        window: AnyWindowHandle,
        desktop: Desktop,
        dialogs: Rc<WindowDialogs>,
        folder: Option<PathBuf>,
        drawn: usize,
    }

    impl Screen {
        fn new() -> Self {
            let text_system = platform::current_platform(true).text_system();
            let mut cx =
                HeadlessAppContext::with_platform(text_system, Arc::new(Assets), platform::current_headless_renderer);
            // Creating the keys of a disk takes a while.
            cx.allow_parking();
            let dialogs = Rc::new(WindowDialogs::default());
            let attached = dialogs.clone();
            let desktop = cx.update(|cx| {
                gpui_kit::init(cx);
                // The dialogs would be invisible, because time does not pass.
                cx.set_reduce_motion(true);
                apply_theme(None, cx);
                Desktop::create(cx)
            });
            let model = desktop.application.clone();
            let opening = cx.update(|cx| {
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1000.), px(700.)),
                    })),
                    ..Default::default()
                };
                gpui_kit::open_window(options, cx, move |window, cx| {
                    attached.attach(window.window_handle());
                    cx.new(|cx| MainView::new(model, window, cx))
                })
            });
            cx.run_until_parked();
            let (window, _) = futures_util::FutureExt::now_or_never(opening).unwrap().unwrap();
            let folder = std::env::var_os("FILEBOXER_SCREENSHOTS").map(PathBuf::from);
            Self { cx, window, desktop, dialogs, folder, drawn: 0 }
        }

        fn draw(&mut self, name: &str) {
            // The list is measured in the first frame, and drawn in the second.
            for _ in 0..3 {
                self.cx.run_until_parked();
                self.cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx)).unwrap();
            }
            if let Some(folder) = &self.folder {
                self.cx.capture_screenshot(self.window).unwrap().save(folder.join(format!("{name}.png"))).unwrap();
            }
            self.drawn += 1;
        }

        fn capture(&mut self) -> Vec<u8> {
            self.cx.capture_screenshot(self.window).expect("the window cannot be drawn").into_raw()
        }

        fn settings(&mut self, change: impl FnOnce(&mut Settings)) {
            let application = self.desktop.application.clone();
            self.cx.update(|cx| {
                application.update(cx, |application, cx| application.change_settings(change, cx));
            });
            self.cx.run_until_parked();
        }

        fn open_sample(&mut self) -> Entity<DiskModel> {
            create_disk_file(&self.desktop.disk_file(), None);
            let (application, path) = (self.desktop.application.clone(), self.desktop.disk_file());
            self.cx.update(|cx| {
                cx.spawn(async move |cx| Application::open(&application, &path, cx).await).detach();
            });
            self.cx.run_until_parked();
            let application = self.desktop.application.clone();
            self.cx.update(|cx| application.read(cx).active_disk().cloned()).expect("the disk did not open")
        }

        fn mode(&mut self, mode: ThemeMode) {
            self.cx
                .update_window(self.window, |_, window, cx| {
                    Theme::change(mode, Some(window), cx);
                    fileboxer_desktop::views::apply_colors(cx);
                })
                .unwrap();
        }

        fn dialog(&mut self, name: &str, create: impl FnOnce(&mut App) -> Dialog) {
            let before = self.capture();
            let dialogs = self.dialogs.clone();
            self.cx.update(|cx| {
                let dialog = create(cx);
                drop(dialogs.show(dialog, cx));
            });
            self.draw(name);
            assert!(before != self.capture(), "{name} is not visible");
        }

        fn close_dialog(&mut self) {
            self.cx.update_window(self.window, |_, window, cx| window.close_all_dialogs(cx)).unwrap();
            self.cx.run_until_parked();
        }
    }

    pub fn run() {
        let mut screen = Screen::new();
        screen.draw("welcome");
        let disk = screen.open_sample();
        main_window(&mut screen, &disk);
        for language in Language::ALL {
            every_dialog(&mut screen, &disk, language);
        }
        println!("{} views were drawn", screen.drawn);
    }

    fn main_window(screen: &mut Screen, disk: &Entity<DiskModel>) {
        screen.settings(|settings| settings.show_hidden = true);
        screen.cx.update(|cx| disk.update(cx, |disk, cx| disk.select(|selection, _| selection.set([1, 2]), cx)));
        for (name, mode) in [
            ("main-large-icons", ViewMode::LargeIcons),
            ("main-small-icons", ViewMode::SmallIcons),
            ("main-list", ViewMode::List),
            ("main-tiles", ViewMode::Tiles),
            ("main-details", ViewMode::Details),
        ] {
            screen.settings(|settings| settings.view_mode = mode);
            screen.draw(name);
        }

        screen.cx.update(|cx| disk.update(cx, |disk, cx| disk.run(DiskCommand::Search, cx).detach()));
        screen.cx.run_until_parked();
        let search = screen.cx.update(|cx| disk.read(cx).search().cloned()).unwrap();
        screen.cx.update(|cx| {
            search.update(cx, |search, cx| {
                search.filter_by_size = true;
                search.sizes[0] = "1".into();
                search.filter_by_date = true;
                search.search(cx).detach();
            });
        });
        screen.cx.run_until_parked();
        screen.draw("search");

        screen.mode(ThemeMode::Dark);
        screen.settings(|settings| {
            settings.debug_mode = true;
            settings.language = Some(Language::Portuguese);
        });
        screen.draw("main-dark-pt");
        screen.dialog("dark-about", |cx| Dialog::About(cx.new(|_| AboutDialog)));
        screen.close_dialog();
        screen.mode(ThemeMode::Light);
        screen.settings(|settings| settings.debug_mode = false);
        screen.cx.update(|cx| search.update(cx, |search, cx| search.close(cx)));
    }

    fn every_dialog(screen: &mut Screen, disk: &Entity<DiskModel>, language: Language) {
        screen.settings(|settings| settings.language = Some(language));
        set_language(Some(language));
        let services = screen.desktop.services.clone();
        let file = screen.desktop.disk_file();
        let (virtual_disk, entries) = screen.cx.update(|cx| {
            let disk = disk.read(cx);
            (disk.disk().clone(), disk.entries().to_vec())
        });
        let code = language.code();
        let mut draw = |name: &str, create: &mut dyn FnMut(&mut App) -> Dialog| {
            screen.dialog(&format!("{code}-{name}"), create);
            screen.close_dialog();
        };

        draw("about", &mut |cx| Dialog::About(cx.new(|_| AboutDialog)));
        draw("password", &mut |cx| Dialog::Password(cx.new(|_| PasswordDialog::new(&file))));
        draw("change-password", &mut |cx| {
            Dialog::ChangePassword(cx.new(|_| ChangePasswordDialog::new(virtual_disk.clone())))
        });
        draw("disk-properties", &mut |cx| {
            let dialog = DiskPropertiesDialog::new(virtual_disk.clone(), services.clone()).unwrap();
            Dialog::DiskProperties(cx.new(|_| dialog))
        });
        for (name, item) in [("file-properties", entries.last()), ("folder-properties", entries.first())] {
            let item = item.unwrap();
            draw(name, &mut |cx| {
                let dialog = EntryPropertiesDialog::new(virtual_disk.clone(), item).unwrap();
                Dialog::EntryProperties(cx.new(|_| dialog))
            });
        }
        draw("error-report", &mut |cx| {
            let error =
                UnexpectedError { message: "Something broke".into(), details: "Something broke\n  here\n".into() };
            Dialog::ErrorReport(cx.new(|_| ErrorReportDialog::new(error, PathBuf::from("/"))))
        });
        draw("input", &mut |cx| Dialog::Input(cx.new(|_| InputDialog::new("Title", "Value".into(), |_| true))));
        draw("message", &mut |cx| {
            let message = "Do you want to do it?";
            Dialog::Message(cx.new(|_| MessageDialog::new("Title", message, MessageKind::Question)))
        });
        draw("advanced", &mut |cx| Dialog::NewDisk(cx.new(|_| NewDiskDialog::new(services.clone(), true))));
        draw("options", &mut |cx| {
            let settings = services.settings.read(cx).current().clone();
            Dialog::Options(cx.new(|_| OptionsDialog::new(settings, services.clone())))
        });
        draw("select-folder", &mut |cx| {
            let folder = DiskPath::parse("/Photos/2024").unwrap();
            let dialog = SelectFolderDialog::new(
                "Title",
                virtual_disk.clone(),
                "Sample".into(),
                folder,
                false,
                services.clone(),
            );
            Dialog::SelectFolder(cx.new(|_| dialog.unwrap()))
        });

        let wizard = screen.cx.update(|cx| {
            cx.new(|_| {
                let mut dialog = NewDiskDialog::new(services.clone(), false);
                dialog.location = file.with_extension("new").display().to_string();
                dialog.is_encrypted = true;
                dialog.password = "a".into();
                dialog.confirmation = "a".into();
                dialog
            })
        });
        let shown = wizard.clone();
        screen.dialog(&format!("{code}-wizard-1"), |_| Dialog::NewDisk(shown));
        for page in 2..=3 {
            screen.cx.update(|cx| wizard.update(cx, |wizard, cx| wizard.accept(cx).detach()));
            screen.draw(&format!("{code}-wizard-{page}"));
        }
        screen.close_dialog();
    }
}
