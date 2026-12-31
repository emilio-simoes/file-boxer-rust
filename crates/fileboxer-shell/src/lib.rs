//! Integrates the applications of FileBoxer with the desktop of the operating system.

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(windows)]
mod windows;

use std::{env, io, path::Path};

/// The file that the install packages put beside the applications.
const PACKAGE_MARKER: &str = "installed-package";

/// Decides which application opens the disks when they are double-clicked.
pub trait FileAssociation {
    /// Whether the association can be changed.
    fn is_supported(&self) -> bool;

    /// Whether the disks are associated with FileBoxer.
    fn is_associated(&self) -> bool;

    /// Opens the disks with an application.
    ///
    /// # Errors
    /// If the association is not supported, or its files or registry keys cannot be written.
    fn associate(&self, application: &Path) -> io::Result<()>;

    /// Removes the association.
    ///
    /// # Errors
    /// The same as [`associate`](Self::associate).
    fn dissociate(&self) -> io::Result<()>;
}

/// The association of the operating system, for the current user.
#[must_use]
pub fn file_association() -> Box<dyn FileAssociation> {
    let folder = env::current_exe().ok().and_then(|path| Some(path.canonicalize().ok()?.parent()?.to_owned()));
    if folder.is_some_and(|folder| folder.join(PACKAGE_MARKER).exists()) {
        return Box::new(Fixed {
            is_associated: true,
            explanation: "The association belongs to the install package of FileBoxer, and is removed with it.",
        });
    }

    #[cfg(windows)]
    return Box::new(windows::WindowsFileAssociation);

    #[cfg(target_os = "linux")]
    if let Some(folders) = directories::BaseDirs::new() {
        return Box::new(linux::LinuxFileAssociation {
            data_folder: folders.data_local_dir().to_owned(),
            configuration_folder: folders.config_dir().to_owned(),
            run_tool: linux::run_tool,
        });
    }

    #[cfg(not(windows))]
    Box::new(Fixed {
        is_associated: false,
        explanation: "File associations cannot be changed on this operating system.",
    })
}

/// The name of the current user, or an empty text if it is not known.
#[must_use]
pub fn user_name() -> String {
    ["USER", "LOGNAME", "USERNAME"].iter().find_map(|name| env::var(name).ok()).unwrap_or_default()
}

/// An association that cannot be changed.
struct Fixed {
    is_associated: bool,
    explanation: &'static str,
}

impl FileAssociation for Fixed {
    fn is_supported(&self) -> bool {
        false
    }

    fn is_associated(&self) -> bool {
        self.is_associated
    }

    fn associate(&self, _: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, self.explanation))
    }

    fn dissociate(&self) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, self.explanation))
    }
}
