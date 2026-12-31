use std::env;

use gpui_kit::{Context, Task};

use super::Closed;
use crate::{
    errors::describe,
    services::{FileRequest, Services},
    settings::Settings,
    texts::tr,
};

/// Changes the preferences.
pub struct OptionsDialog {
    /// The preferences, which are only saved if the user accepts them.
    pub settings: Settings,
    /// The folder for logs and reports.
    pub log_folder: String,
    /// Whether the disks open with this application.
    pub is_associated: bool,
    /// What went wrong.
    pub error: String,
    services: Services,
}

impl OptionsDialog {
    /// Creates the dialog with the current preferences.
    pub fn new(settings: Settings, services: Services) -> Self {
        Self {
            log_folder: settings.log_folder.display().to_string(),
            settings,
            is_associated: services.association.is_associated(),
            error: String::new(),
            services,
        }
    }

    /// Whether the application that opens the disks can be changed.
    pub fn can_associate(&self) -> bool {
        self.services.association.is_supported()
    }

    /// Chooses the folder for logs and reports.
    pub fn browse(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            if let Some(path) = services.pick_one(tr("LogFolder"), FileRequest::Folders { many: false }, cx).await {
                let _ = this.update(cx, |this, cx| {
                    this.log_folder = path.display().to_string();
                    cx.notify();
                });
            }
        })
    }

    /// Goes back to the original preferences, if the user agrees.
    pub fn restore_defaults(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            if services.confirm(tr("RestoreDefaults"), tr("ConfirmRestoreDefaults"), cx).await {
                let _ = this.update(cx, |this, cx| {
                    this.settings = Settings::default();
                    this.log_folder = this.settings.log_folder.display().to_string();
                    cx.notify();
                });
            }
        })
    }

    /// Saves the preferences.
    pub fn accept(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.log_folder.trim().is_empty() {
            self.error = tr("ErrorFolderMissing").into();
            cx.notify();
            return Task::ready(());
        }

        let association = &self.services.association;
        let mut result = Ok(());
        if self.is_associated != association.is_associated() {
            result = if self.is_associated {
                env::current_exe().and_then(|path| association.associate(&path))
            } else {
                association.dissociate()
            };
        }
        let wanted = self.settings.clone();
        let log_folder = self.log_folder.clone().into();
        self.services.settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    // The rest changes outside this dialog, even while it is open.
                    settings.language = wanted.language;
                    settings.show_hidden = wanted.show_hidden;
                    settings.double_click_shows_properties = wanted.double_click_shows_properties;
                    settings.debug_mode = wanted.debug_mode;
                    settings.save_log_on_exit = wanted.save_log_on_exit;
                    settings.log_folder = log_folder;
                    settings.advanced_mode = wanted.advanced_mode;
                    settings.offer_error_reports = wanted.offer_error_reports;
                },
                cx,
            );
        });
        match result {
            Ok(()) => {
                cx.emit(Closed);
            }
            Err(error) => {
                self.is_associated = association.is_associated();
                self.error = describe(&error.into());
                cx.notify();
            }
        }
        Task::ready(())
    }
}
