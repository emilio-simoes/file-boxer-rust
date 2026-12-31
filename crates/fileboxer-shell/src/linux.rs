use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::FileAssociation;

const MIME_TYPE: &str = "application/x-fileboxer-disk";
const DESKTOP_FILE: &str = "fileboxer.desktop";
const ICON: &str = "fileboxer.svg";

const MIME_DEFINITION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-fileboxer-disk">
    <comment>FileBoxer virtual disk</comment>
    <comment xml:lang="es">Disco virtual de FileBoxer</comment>
    <comment xml:lang="fr">Disque virtuel FileBoxer</comment>
    <comment xml:lang="pt">Disco virtual do FileBoxer</comment>
    <glob pattern="*.fbox"/>
  </mime-type>
</mime-info>
"#;

/// Uses the files that the freedesktop.org specifications define, which most desktops read.
pub(crate) struct LinuxFileAssociation {
    pub data_folder: PathBuf,
    pub configuration_folder: PathBuf,
    pub run_tool: fn(&str, &[&str]),
}

/// Runs a tool of the desktop. They only refresh caches, so without them the desktop notices the files later.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn run_tool(name: &str, arguments: &[&str]) {
    let _ =
        Command::new(name).args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

impl LinuxFileAssociation {
    fn desktop_file(&self) -> PathBuf {
        self.data_folder.join("applications").join(DESKTOP_FILE)
    }

    fn mime_file(&self) -> PathBuf {
        self.data_folder.join("mime/packages/fileboxer.xml")
    }

    fn icon_file(&self) -> PathBuf {
        self.data_folder.join("icons/hicolor/scalable/apps").join(ICON)
    }

    fn refresh(&self) {
        let run = |tool, folder| (self.run_tool)(tool, &[&self.data_folder.join(folder).to_string_lossy()]);
        run("update-mime-database", "mime");
        run("update-desktop-database", "applications");
    }

    fn remove_default(&self) -> io::Result<()> {
        let path = self.configuration_folder.join("mimeapps.list");
        let Ok(content) = fs::read_to_string(&path) else {
            return Ok(());
        };
        let is_ours = |line: &str| line.strip_prefix(MIME_TYPE).is_some_and(|rest| rest.starts_with('='));
        let kept: String = content.split_inclusive('\n').filter(|line| !is_ours(line)).collect();
        if kept == content { Ok(()) } else { fs::write(path, kept) }
    }
}

impl FileAssociation for LinuxFileAssociation {
    fn is_supported(&self) -> bool {
        true
    }

    fn is_associated(&self) -> bool {
        self.desktop_file().exists() && self.mime_file().exists()
    }

    fn associate(&self, application: &Path) -> io::Result<()> {
        let name = application.to_str().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "The path of the application must be valid Unicode text.")
        })?;
        write(&self.mime_file(), MIME_DEFINITION)?;
        write(
            &self.desktop_file(),
            &format!(
                "[Desktop Entry]
Type=Application
Name=FileBoxer
Comment=Keep files in a compressed and encrypted virtual disk
Comment[es]=Guarde ficheros en un disco virtual comprimido y cifrado
Comment[fr]=Conservez des fichiers dans un disque virtuel compressé et chiffré
Comment[pt]=Guarde ficheiros num disco virtual comprimido e encriptado
Exec={} %f
Icon=fileboxer
Terminal=false
Categories=Utility;Archiving;
MimeType={MIME_TYPE};
",
                quote(name)
            ),
        )?;

        let icon = application.with_file_name(ICON);
        if icon.exists() {
            create_parent(&self.icon_file())?;
            fs::copy(icon, self.icon_file())?;
        }

        self.refresh();
        (self.run_tool)("xdg-mime", &["default", DESKTOP_FILE, MIME_TYPE]);
        Ok(())
    }

    fn dissociate(&self) -> io::Result<()> {
        for file in [self.desktop_file(), self.mime_file(), self.icon_file()] {
            if file.exists() {
                fs::remove_file(file)?;
            }
        }

        self.remove_default()?;
        self.refresh();
        Ok(())
    }
}

fn create_parent(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), fs::create_dir_all)
}

fn write(path: &Path, content: &str) -> io::Result<()> {
    create_parent(path)?;
    fs::write(path, content)
}

/// Quotes the path of a program for the `Exec` key.
fn quote(path: &str) -> String {
    let mut argument = String::new();
    for c in path.chars() {
        match c {
            '%' => argument.push('%'),
            '\\' | '"' | '`' | '$' => argument.push('\\'),
            _ => {}
        }
        argument.push(c);
    }
    // The value of any key has one more level of escaping.
    format!("\"{}\"", argument.replace('\\', "\\\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn association(folder: &Path) -> LinuxFileAssociation {
        LinuxFileAssociation {
            data_folder: folder.join("data"),
            configuration_folder: folder.join("configuration"),
            run_tool: |_, _| {},
        }
    }

    #[test]
    fn the_association_can_be_created_and_removed() {
        let folder = tempfile::tempdir().unwrap();
        let association = association(folder.path());
        let application = folder.path().join("fileboxer");
        fs::write(folder.path().join(ICON), "icon").unwrap();
        assert!(!association.is_associated());

        association.associate(&application).unwrap();
        assert!(association.is_associated());
        assert_eq!(fs::read_to_string(association.icon_file()).unwrap(), "icon");
        let desktop_file = fs::read_to_string(association.desktop_file()).unwrap();
        assert!(desktop_file.contains(&format!("Exec={} %f\n", quote(application.to_str().unwrap()))));

        let defaults = folder.path().join("configuration/mimeapps.list");
        write(&defaults, &format!("[Default Applications]\n{MIME_TYPE}=fileboxer.desktop\ntext/plain=a.desktop\n"))
            .unwrap();
        association.dissociate().unwrap();
        assert!(!association.is_associated());
        assert!(!association.icon_file().exists());
        assert_eq!(fs::read_to_string(defaults).unwrap(), "[Default Applications]\ntext/plain=a.desktop\n");
        association.dissociate().unwrap();
    }

    #[test]
    fn special_characters_in_the_path_are_quoted() {
        assert_eq!(quote("/a b/file"), r#""/a b/file""#);
        assert_eq!(quote(r#"/$a/100%/"b""#), r#""/\\$a/100%%/\\"b\\"""#);
        assert_eq!(quote(r"/a\b"), r#""/a\\\\b""#);
    }
}
