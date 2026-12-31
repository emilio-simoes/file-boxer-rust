//! Prepares an application whose dialogs are answered by the tests, and a disk with some files.

#![allow(dead_code)]

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
};

use fileboxer::{Attributes, DiskOptions, Encryption, VirtualDisk};
use fileboxer_desktop::{
    application::Application,
    commands::{AppCommand, DiskCommand},
    dialogs::{Dialog, MessageKind},
    disk::DiskModel,
    services::{Dialogs, FileRequest, Services},
    settings::Settings,
    texts::{Language, set_language},
    views::WindowDialogs,
};
use fileboxer_shell::FileAssociation;
use futures_util::future::LocalBoxFuture;
use gpui_kit::{App, AppContext as _, AsyncApp, Entity, TestAppContext};
use tempfile::TempDir;

/// The lowest number of iterations that a disk can have.
pub const FAST_ITERATIONS: u32 = 210_000;

type Answer = Rc<dyn Fn(Dialog, AsyncApp) -> LocalBoxFuture<'static, ()>>;

/// Answers the dialogs without showing them. By default they are closed without accepting them.
#[derive(Default)]
pub struct FakeDialogs {
    pub shown: RefCell<Vec<Dialog>>,
    pub files: RefCell<VecDeque<PathBuf>>,
    /// Shows the dialogs, instead of answering them.
    pub real: RefCell<Option<Rc<WindowDialogs>>>,
    answer: RefCell<Option<Answer>>,
}

impl FakeDialogs {
    pub fn answer<F: Future<Output = ()> + 'static>(&self, answer: impl Fn(Dialog, AsyncApp) -> F + 'static) {
        self.answer.replace(Some(Rc::new(move |dialog, cx| Box::pin(answer(dialog, cx)))));
    }

    /// Accepts the messages.
    pub fn answer_yes(&self) {
        self.answer(async |dialog, mut cx| {
            if let Dialog::Message(message) = dialog {
                message.update(&mut cx, |message, cx| message.accept(cx));
            }
        });
    }

    /// The messages of the errors that were shown.
    pub fn errors(&self, cx: &TestAppContext) -> Vec<String> {
        let shown = self.shown.borrow();
        let messages = shown.iter().filter_map(|dialog| match dialog {
            Dialog::Message(message) => {
                Some(message.read_with(cx, |message, _| (message.kind, message.message.clone())))
            }
            _ => None,
        });
        messages.filter(|(kind, _)| *kind == MessageKind::Error).map(|(_, message)| message).collect()
    }

    pub fn choose(&self, path: impl Into<PathBuf>) {
        self.files.borrow_mut().push_back(path.into());
    }
}

/// The dialogs of a test, which can be shared.
#[derive(Clone, Default)]
pub struct SharedDialogs(pub Rc<FakeDialogs>);

impl Dialogs for SharedDialogs {
    fn show(&self, dialog: Dialog, cx: &mut App) -> LocalBoxFuture<'static, ()> {
        self.0.shown.borrow_mut().push(dialog.clone());
        if let Some(real) = &*self.0.real.borrow() {
            return real.show(dialog, cx);
        }
        let answer = self.0.answer.borrow().clone();
        Box::pin(cx.spawn(async move |cx| {
            if let Some(answer) = answer {
                answer(dialog, cx.clone()).await;
            }
        }))
    }

    fn pick(&self, _: String, _: FileRequest, _: &mut App) -> LocalBoxFuture<'static, Vec<PathBuf>> {
        let file = self.0.files.borrow_mut().pop_front();
        Box::pin(async move { file.into_iter().collect() })
    }
}

/// An association that changes nothing in the computer.
#[derive(Clone, Default)]
pub struct FakeAssociation(pub Rc<Cell<bool>>);

impl FileAssociation for FakeAssociation {
    fn is_supported(&self) -> bool {
        true
    }

    fn is_associated(&self) -> bool {
        self.0.get()
    }

    fn associate(&self, _: &Path) -> io::Result<()> {
        self.0.set(true);
        Ok(())
    }

    fn dissociate(&self) -> io::Result<()> {
        self.0.set(false);
        Ok(())
    }
}

/// The application of a test.
pub struct Desktop {
    pub folder: TempDir,
    pub dialogs: Rc<FakeDialogs>,
    pub association: FakeAssociation,
    pub services: Services,
    pub application: Entity<Application>,
}

impl Desktop {
    /// Creates the application without disks.
    pub fn new(cx: &mut TestAppContext) -> Self {
        cx.update(Self::create)
    }

    /// Creates the application without disks.
    pub fn create(cx: &mut App) -> Self {
        let folder = tempfile::Builder::new().prefix("fileboxer-desktop-").tempdir().unwrap();
        let (dialogs, association) = (SharedDialogs::default(), FakeAssociation::default());
        let settings = folder.path().join("settings.json");
        let services = Services::new(Rc::new(dialogs.clone()), settings, Rc::new(association.clone()), cx);
        let log_folder = folder.path().join("logs");
        services.settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.log_folder = log_folder;
                    settings.language = Some(Language::English);
                },
                cx,
            );
        });
        set_language(Some(Language::English));
        let application = cx.new(|cx| Application::new(services.clone(), cx));
        Self { folder, dialogs: dialogs.0, association, services, application }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Where the disk with some files is.
    pub fn disk_file(&self) -> PathBuf {
        self.path("sample.fbox")
    }

    pub fn create_disk_file(&self, name: &str, password: Option<&str>) -> PathBuf {
        let path = self.path(name);
        create_disk_file(&path, password);
        path
    }

    pub fn create_host_file(&self, name: &str, content: &str) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, content).unwrap();
        path
    }

    pub async fn open(&self, path: &Path, cx: &TestAppContext) {
        Application::open(&self.application, path, &mut cx.to_async()).await;
    }

    pub async fn open_sample(&self, cx: &TestAppContext) -> Entity<DiskModel> {
        self.create_disk_file("sample.fbox", None);
        self.open(&self.disk_file(), cx).await;
        self.disk(cx)
    }

    /// The visible disk.
    pub fn disk(&self, cx: &TestAppContext) -> Entity<DiskModel> {
        self.application.read_with(cx, |application, _| application.active_disk().cloned()).expect("no disk is open")
    }

    pub async fn run(&self, command: AppCommand, cx: &mut TestAppContext) {
        self.application.update(cx, |application, cx| application.run(command, cx)).await;
    }

    pub fn update_settings(&self, change: impl FnOnce(&mut Settings), cx: &mut TestAppContext) {
        self.application.update(cx, |application, cx| application.change_settings(change, cx));
        cx.run_until_parked();
    }
}

pub fn create_disk_file(path: &Path, password: Option<&str>) {
    let options = DiskOptions {
        label: Some(
            if path.ends_with("sample.fbox") { "Sample" } else { path.file_stem().unwrap().to_str().unwrap() }.into(),
        ),
        owner: "me".into(),
        encryption: if password.is_some() { Encryption::Aes256Gcm } else { Encryption::None },
        password: password.map(Into::into),
        key_derivation_iterations: FAST_ITERATIONS,
        ..DiskOptions::default()
    };
    let disk = VirtualDisk::create(path, &options).unwrap();
    let files = disk.files();
    files.create_directory("/Music").unwrap();
    files.write("/Photos/beach.jpg", &*vec![0; 300_000]).unwrap();
    files.write("/Photos/2024/snow.png", &*vec![0; 2000]).unwrap();
    files.write("/notes.txt", &b"Remember the milk"[..]).unwrap();
    files.write("/song.mp3", &*vec![0; 4_000_000]).unwrap();
    files.write("/secret.txt", &b"hidden"[..]).unwrap();
    files.set_attributes("/secret.txt", Attributes { hidden: true, read_only: false }).unwrap();
}

/// Shortens the tests of a disk.
pub trait DiskTest {
    fn run(&self, command: DiskCommand, cx: &mut TestAppContext) -> impl Future<Output = ()>;
    fn can(&self, command: DiskCommand, cx: &mut TestAppContext) -> bool;
    fn go_to(&self, address: &str, cx: &mut TestAppContext) -> impl Future<Output = ()>;
    fn names(&self, cx: &TestAppContext) -> Vec<String>;
    fn select(&self, names: &[&str], cx: &mut TestAppContext);
    fn selected(&self, cx: &TestAppContext) -> Vec<String>;
    fn address(&self, cx: &TestAppContext) -> String;
    fn text(&self, path: &str, cx: &TestAppContext) -> String;
    fn exists(&self, path: &str, cx: &TestAppContext) -> bool;
}

impl DiskTest for Entity<DiskModel> {
    async fn run(&self, command: DiskCommand, cx: &mut TestAppContext) {
        self.update(cx, |disk, cx| disk.run(command, cx)).await;
    }

    fn can(&self, command: DiskCommand, cx: &mut TestAppContext) -> bool {
        self.read_with(cx, |disk, cx| disk.can(command, cx))
    }

    async fn go_to(&self, address: &str, cx: &mut TestAppContext) {
        self.update(cx, |disk, cx| disk.go_to(address, cx)).await;
    }

    fn names(&self, cx: &TestAppContext) -> Vec<String> {
        self.read_with(cx, |disk, _| disk.entries().iter().map(|item| item.name().to_owned()).collect())
    }

    fn select(&self, names: &[&str], cx: &mut TestAppContext) {
        self.update(cx, |disk, cx| {
            let find =
                |name: &&str| disk.entries().iter().position(|item| item.name() == *name).expect("no such entry");
            let positions: Vec<usize> = names.iter().map(find).collect();
            disk.select(|selection, _| selection.set(positions), cx);
        });
    }

    fn selected(&self, cx: &TestAppContext) -> Vec<String> {
        self.read_with(cx, |disk, _| disk.selected_paths().iter().map(|path| path.name().to_owned()).collect())
    }

    fn address(&self, cx: &TestAppContext) -> String {
        self.read_with(cx, |disk, _| disk.address().to_owned())
    }

    fn text(&self, path: &str, cx: &TestAppContext) -> String {
        self.read_with(cx, |disk, _| String::from_utf8(disk.disk().files().read(path).unwrap()).unwrap())
    }

    fn exists(&self, path: &str, cx: &TestAppContext) -> bool {
        self.read_with(cx, |disk, _| disk.disk().files().exists(path))
    }
}
