use std::{io, path::Path, ptr};

use windows_registry::CURRENT_USER;
use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

use crate::FileAssociation;

const EXTENSION: &str = r"Software\Classes\.fbox";
const PROGRAM_ID: &str = "FileBoxer.VirtualDisk";
const PROGRAM: &str = r"Software\Classes\FileBoxer.VirtualDisk";

/// Uses the registry of the current user.
pub(crate) struct WindowsFileAssociation;

impl FileAssociation for WindowsFileAssociation {
    fn is_supported(&self) -> bool {
        true
    }

    fn is_associated(&self) -> bool {
        CURRENT_USER.open(EXTENSION).and_then(|key| key.get_string("")).is_ok_and(|value| value == PROGRAM_ID)
    }

    fn associate(&self, application: &Path) -> io::Result<()> {
        let application = application.display();
        set_default(PROGRAM, "FileBoxer virtual disk")?;
        set_default(&format!(r"{PROGRAM}\DefaultIcon"), &format!("\"{application}\",0"))?;
        set_default(&format!(r"{PROGRAM}\shell\open\command"), &format!("\"{application}\" \"%1\""))?;
        set_default(EXTENSION, PROGRAM_ID)?;
        notify();
        Ok(())
    }

    fn dissociate(&self) -> io::Result<()> {
        if self.is_associated() {
            CURRENT_USER.remove_tree(EXTENSION)?;
        }
        if CURRENT_USER.open(PROGRAM).is_ok() {
            CURRENT_USER.remove_tree(PROGRAM)?;
        }
        notify();
        Ok(())
    }
}

fn set_default(path: &str, value: &str) -> io::Result<()> {
    Ok(CURRENT_USER.create(path)?.set_string("", value)?)
}

/// Tells Windows Explorer to read the associations again.
#[allow(unsafe_code)]
fn notify() {
    // SAFETY: this event does not use the last two parameters, which must be null.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, ptr::null(), ptr::null()) };
}
