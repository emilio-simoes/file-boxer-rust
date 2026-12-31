use std::path::{Path, PathBuf, absolute};

use fileboxer::{ClusterSize, Compression, DiskOptions, Encryption, Error, VirtualDisk};
use gpui_kit::{Context, Entity, Task};

use super::Closed;
use crate::{
    errors::describe,
    formatting::{read_size, size},
    services::{FileKind, FileRequest, Services},
    texts::{tr, tr_with},
};

/// A step of the creation of a disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NewDiskPage {
    /// Where the file is and how to identify it.
    Location,
    /// Whether it has a password.
    Security,
    /// How it is compressed and how much it can grow.
    Options,
    /// The disk is ready.
    Finished,
}

/// Creates a disk, step by step or with a single form.
pub struct NewDiskDialog {
    /// Whether there is a single form.
    pub is_advanced: bool,
    /// The step.
    pub page: NewDiskPage,
    /// Where the file will be.
    pub location: String,
    /// The label.
    pub label: String,
    /// The owner.
    pub owner: String,
    /// Whether the disk has a password.
    pub is_encrypted: bool,
    /// How it is encrypted.
    pub encryption: Encryption,
    /// The password.
    pub password: String,
    /// The same as the password.
    pub confirmation: String,
    /// Whether the files are compressed.
    pub is_compressed: bool,
    /// How they are compressed.
    pub compression: Compression,
    /// The size of the clusters.
    pub cluster_size: ClusterSize,
    /// The maximum size, or nothing to use the custom one.
    pub maximum_size: Option<u64>,
    /// The maximum size as the user writes it.
    pub custom_size: String,
    /// What is wrong.
    pub error: String,
    /// Whether the disk is being created.
    pub is_creating: bool,
    /// The disk, when it is ready.
    pub disk: Option<VirtualDisk>,
    services: Services,
    /// How slow the password is to check. Only tests need another value.
    pub key_derivation_iterations: u32,
}

const MEGABYTE: u64 = 1 << 20;
const GIGABYTE: u64 = 1 << 30;

impl NewDiskDialog {
    /// Creates the dialog.
    pub fn new(services: Services, is_advanced: bool) -> Self {
        Self {
            is_advanced,
            page: NewDiskPage::Location,
            location: String::new(),
            label: String::new(),
            owner: fileboxer_shell::user_name(),
            is_encrypted: false,
            encryption: Encryption::Aes256Gcm,
            password: String::new(),
            confirmation: String::new(),
            is_compressed: true,
            compression: Compression::Zstandard,
            cluster_size: ClusterSize::Default,
            maximum_size: Some(DiskOptions::DEFAULT_MAXIMUM_LENGTH),
            custom_size: String::new(),
            error: String::new(),
            is_creating: false,
            disk: None,
            services,
            key_derivation_iterations: DiskOptions::default().key_derivation_iterations,
        }
    }

    /// The maximum sizes to choose from, and their descriptions.
    pub fn maximum_sizes() -> Vec<(Option<u64>, String)> {
        let sizes = [
            (700 * MEGABYTE, Some("SizeCd")),
            (GIGABYTE, None),
            (2 * GIGABYTE, Some("SizeDefault")),
            (4300 * MEGABYTE, Some("SizeDvd")),
            (16 * GIGABYTE, None),
        ];
        sizes
            .into_iter()
            .map(|(bytes, key)| (Some(bytes), key.map_or_else(|| size(bytes), |key| tr_with(key, &[&size(bytes)]))))
            .chain([(None, tr("SizeCustom").into())])
            .collect()
    }

    /// The text of the button to go on.
    pub fn accept_text(&self) -> &'static str {
        match self.page {
            _ if self.is_advanced => tr("Create"),
            NewDiskPage::Options => tr("Create"),
            NewDiskPage::Finished => tr("Finish"),
            _ => tr("Next"),
        }
    }

    /// Whether there is a step before this one.
    pub fn can_go_back(&self) -> bool {
        !self.is_creating && matches!(self.page, NewDiskPage::Security | NewDiskPage::Options)
    }

    /// Changes between the single form and the steps.
    pub fn set_advanced(&mut self, is_advanced: bool, cx: &mut Context<Self>) {
        if !self.is_creating {
            self.is_advanced = is_advanced;
            self.page = NewDiskPage::Location;
            self.error.clear();
            cx.notify();
        }
    }

    /// Chooses where the file will be.
    pub fn browse(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let name = format!("{}.{}", tr("NewDiskFileName"), VirtualDisk::FILE_EXTENSION);
            let request = FileRequest::NewFile { kind: FileKind::Disk, name };
            let Some(mut path) = services.pick_one(tr("NewDiskTitle"), request, cx).await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension(VirtualDisk::FILE_EXTENSION);
            }
            let _ = this.update(cx, |this, cx| {
                if this.label.is_empty() {
                    this.label = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                }
                this.location = path.display().to_string();
                cx.notify();
            });
        })
    }

    /// Goes to the step before.
    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.can_go_back() {
            self.error.clear();
            self.page = if self.page == NewDiskPage::Options { NewDiskPage::Security } else { NewDiskPage::Location };
            cx.notify();
        }
    }

    /// Goes to the next step, or creates the disk.
    pub fn accept(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.is_creating {
            return Task::ready(());
        }
        cx.notify();
        if self.is_advanced {
            return self.create(cx);
        }
        let (check, next) = match self.page {
            NewDiskPage::Location => (self.check_location(), NewDiskPage::Security),
            NewDiskPage::Security => (self.check_security(), NewDiskPage::Options),
            NewDiskPage::Options => return self.create(cx),
            NewDiskPage::Finished => {
                cx.emit(Closed);
                return Task::ready(());
            }
        };
        match check {
            Ok(()) => {
                self.error.clear();
                self.page = next;
            }
            Err(error) => self.error = error,
        }
        Task::ready(())
    }

    fn check_location(&self) -> Result<(), String> {
        if self.location.trim().is_empty() {
            return Err(tr("ErrorLocationMissing").into());
        }
        let folder = absolute(&self.location).ok().and_then(|path| path.parent().map(Path::to_owned));
        if folder.is_some_and(|folder| folder.is_dir()) { Ok(()) } else { Err(tr("ErrorFolderMissing").into()) }
    }

    fn check_security(&self) -> Result<(), String> {
        if self.is_encrypted && self.password.is_empty() {
            Err(tr("ErrorPasswordMissing").into())
        } else if self.is_encrypted && self.password != self.confirmation {
            Err(tr("ErrorPasswordsDiffer").into())
        } else {
            Ok(())
        }
    }

    fn check_options(&self) -> Result<u64, String> {
        self.maximum_size
            .or_else(|| read_size(&self.custom_size).filter(|size| *size >= DiskOptions::MINIMUM_MAXIMUM_LENGTH))
            .ok_or_else(|| tr_with("ErrorInvalidSize", &[&size(DiskOptions::MINIMUM_MAXIMUM_LENGTH)]))
    }

    fn create(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let checked = self.check_location().and_then(|()| self.check_security()).and_then(|()| self.check_options());
        let maximum_length = match checked {
            Ok(maximum_length) => maximum_length,
            Err(error) => {
                self.error = error;
                return Task::ready(());
            }
        };
        let label = self.label.trim();
        let options = DiskOptions {
            label: (!label.is_empty()).then(|| label.to_owned()),
            owner: self.owner.trim().into(),
            cluster_size: self.cluster_size,
            compression: if self.is_compressed { self.compression } else { Compression::None },
            encryption: if self.is_encrypted { self.encryption } else { Encryption::None },
            password: self.is_encrypted.then(|| self.password.clone()),
            key_derivation_iterations: self.key_derivation_iterations,
            maximum_length,
            ..DiskOptions::default()
        };
        self.error.clear();
        self.is_creating = true;
        let (this, services, path) = (cx.entity(), self.services.clone(), PathBuf::from(&self.location));
        cx.spawn(async move |_, cx| {
            let mut options = options;
            let result = loop {
                let (path, options_to_use) = (path.clone(), options.clone());
                let creation =
                    cx.background_executor().spawn(async move { VirtualDisk::create(path, &options_to_use) });
                match creation.await {
                    Err(error @ Error::HostFileExists(_)) => {
                        let question = format!("{} {}", describe(&error), tr("ConfirmReplace"));
                        if !services.confirm(tr("NewDiskTitle"), question, cx).await {
                            break None;
                        }
                        options.overwrite = true;
                    }
                    result => break Some(result),
                }
            };
            Self::finish(&this, result, cx);
        })
    }

    fn finish(this: &Entity<Self>, result: Option<Result<VirtualDisk, Error>>, cx: &mut gpui_kit::AsyncApp) {
        this.update(cx, |this, cx| {
            this.is_creating = false;
            match result {
                Some(Ok(disk)) => {
                    this.disk = Some(disk);
                    if this.is_advanced {
                        cx.emit(Closed);
                    } else {
                        this.page = NewDiskPage::Finished;
                    }
                }
                Some(Err(error)) => this.error = describe(&error),
                None => {}
            }
            cx.notify();
        });
    }
}
