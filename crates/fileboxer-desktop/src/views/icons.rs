//! The pictures of the application.

use std::borrow::Cow;

use gpui_kit::{
    AssetSource, Hsla, Result, SharedString, Styled, Svg,
    assets::{Assets as ComponentAssets, icon_assets},
    rgb, svg,
};

use crate::entries::EntryIcon;

/// The path of the logo.
pub const LOGO: &str = "fileboxer/logo.png";

/// Blue, for disks.
pub const BLUE: u32 = 0x004A_86D8;
/// Orange, for folders.
pub const ORANGE: u32 = 0x00F0_A63C;
/// Green, for new things.
pub const GREEN: u32 = 0x003F_A37C;
/// Red, for what cannot be undone and errors.
pub const RED: u32 = 0x00D2_504E;

icon_assets!(
    ToolbarIcons,
    [
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        ChevronDown,
        ChevronRight,
        ChevronUp,
        CircleQuestionMark,
        CircleX,
        ClipboardPaste,
        Copy,
        FilePlus,
        FolderInput,
        FolderOpen,
        FolderOutput,
        FolderPlus,
        HardDrive,
        Info,
        PencilLine,
        Plus,
        RefreshCw,
        Scissors,
        Search,
        Trash,
        X,
    ]
);

/// The pictures of the application and those of its components.
pub struct Assets;

macro_rules! files {
    ($($name:literal),* $(,)?) => {
        const FILES: &[(&str, &[u8])] = &[
            (LOGO, include_bytes!("../../assets/fileboxer.png")),
            $((concat!("fileboxer/", $name, ".svg"), include_bytes!(concat!("../../assets/icons/", $name, ".svg")))),*
        ];
    };
}

files!("disk", "file-archive", "file-audio", "file-image", "file-text", "file-video", "file", "folder", "recycle-bin");

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, content)) = FILES.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(content)));
        }
        match ToolbarIcons.load(path)? {
            Some(content) => Ok(Some(content)),
            None => ComponentAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names = ToolbarIcons.list(path)?;
        names.extend(ComponentAssets.list(path)?);
        names.extend(FILES.iter().map(|(name, _)| *name).filter(|name| name.starts_with(path)).map(SharedString::from));
        Ok(names)
    }
}

/// The picture of an entry, in its colour.
pub fn entry_icon(icon: EntryIcon) -> Svg {
    let (path, color) = match icon {
        EntryIcon::Disk => ("fileboxer/disk.svg", BLUE),
        EntryIcon::Folder => ("fileboxer/folder.svg", ORANGE),
        EntryIcon::RecycleBin => ("fileboxer/recycle-bin.svg", 0x008C_9BB0),
        EntryIcon::File => ("fileboxer/file.svg", 0x008C_9BB0),
        EntryIcon::Text => ("fileboxer/file-text.svg", 0x005B_8FD0),
        EntryIcon::Image => ("fileboxer/file-image.svg", GREEN),
        EntryIcon::Audio => ("fileboxer/file-audio.svg", 0x00A6_6BC9),
        EntryIcon::Video => ("fileboxer/file-video.svg", 0x00D0_607A),
        EntryIcon::Archive => ("fileboxer/file-archive.svg", 0x00C0_8A3E),
    };
    svg().path(path).flex_none().size_4().text_color(color_of(color))
}

/// A colour from its hexadecimal number.
pub fn color_of(color: u32) -> Hsla {
    rgb(color).into()
}
