use std::{
    fmt,
    fs::{self, File, FileTimes, Metadata, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use jiff::Timestamp;

use crate::{
    DiskPath, Entry, Error, IntoDiskPath, Monitor, Result, dates,
    error::AtPath,
    monitor::Tracker,
    session::{OpenDisk, Session},
    storage::{
        blob::Blob,
        file::{TemporaryFile, full_path},
    },
    tree::Node,
};

const BUFFER_SIZE: usize = 128 * 1024;

/// How files are imported and exported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferOptions {
    /// Whether existing files are replaced. The default is to fail.
    pub overwrite: bool,
    /// Whether the creation and modification dates are kept, which is the default.
    pub preserve_dates: bool,
    /// Whether hidden files are included, which is the default.
    pub include_hidden: bool,
}

impl Default for TransferOptions {
    fn default() -> Self {
        Self { overwrite: false, preserve_dates: true, include_hidden: true }
    }
}

impl TransferOptions {
    /// The default options, but replacing the files that exist.
    #[must_use]
    pub fn overwriting() -> Self {
        Self { overwrite: true, ..Self::default() }
    }
}

/// Copies files between a disk and the computer. Get it with [`VirtualDisk::transfer`](crate::VirtualDisk::transfer).
#[derive(Clone, Copy)]
pub struct Transfer<'a> {
    pub(crate) session: &'a Session,
}

impl fmt::Debug for Transfer<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transfer").finish_non_exhaustive()
    }
}

struct ImportItem {
    source: PathBuf,
    metadata: Metadata,
    target: DiskPath,
}

struct ExportItem {
    source: DiskPath,
    target: PathBuf,
    /// Nothing for directories.
    file: Option<Option<Arc<Blob>>>,
    created_on: Timestamp,
    modified_on: Timestamp,
}

impl Transfer<'_> {
    /// Copies files and directories of the computer into a directory of the disk, which is created if it does not exist.
    ///
    /// If anything fails, nothing is imported. Links to files are imported as the files that they point to, and links to directories
    /// are not followed.
    ///
    /// # Errors
    /// [`Error::AlreadyExists`] if a file exists and the options do not replace it, [`Error::DiskFull`] if the files do not fit,
    /// [`Error::Io`] if a file cannot be read, or [`Error::Cancelled`].
    pub fn import<S: AsRef<Path>>(
        &self,
        sources: impl IntoIterator<Item = S>,
        destination: impl IntoDiskPath,
        options: &TransferOptions,
        monitor: &mut Monitor<'_>,
    ) -> Result<Vec<Entry>> {
        let destination = destination.into_disk_path()?;
        let mut items = Vec::new();
        let mut roots = Vec::new();
        for source in sources {
            let source = full_path(source.as_ref())?;
            let metadata = fs::metadata(&source).at(&source)?;
            // The root of the computer has no name to use, so its contents go directly to the destination.
            let target = match source.file_name() {
                Some(name) => destination.append(&entry_name(&source, name)?),
                None => destination.clone(),
            };
            roots.push(target.clone());
            collect_host_entries(source, metadata, target, *options, &mut items, monitor)?;
        }

        let files = || items.iter().filter(|item| !item.metadata.is_dir());
        let mut tracker = Tracker::new(monitor, files().count(), files().map(|item| item.metadata.len()).sum());
        self.session.change(|disk| {
            disk.ensure_directory(&destination)?;
            let mut new_directories = Vec::new();
            for item in &items {
                tracker.check()?;
                if item.metadata.is_dir() {
                    if disk.state()?.root.find(&item.target).is_none() {
                        new_directories.push(item);
                    }
                    disk.ensure_directory(&item.target)?;
                } else {
                    import_file(disk, item, *options, &mut tracker)?;
                }
            }

            if options.preserve_dates {
                // Adding files changes the date of their directory, so directories are the last ones.
                for item in new_directories {
                    copy_dates(&item.metadata, disk.state_mut()?.get_mut(&item.target)?);
                }
            }

            let describer = disk.describer();
            roots.iter().map(|root| Ok(describer.entry(disk.state()?.get(root)?, root))).collect()
        })
    }

    /// Copies files and directories of the disk into a directory of the computer, which is created if it does not exist.
    ///
    /// It returns the paths of what was created. Exporting the root exports its contents. Characters that the computer does not
    /// accept in names are replaced by `_`.
    ///
    /// # Errors
    /// [`Error::NotFound`] if a path does not exist, [`Error::HostFileExists`] if a file exists and the options do not replace it,
    /// [`Error::Corrupted`] if a file is damaged, [`Error::Io`] if a file cannot be written, or [`Error::Cancelled`]. The files that
    /// were already exported are kept.
    pub fn export<P: IntoDiskPath>(
        &self,
        sources: impl IntoIterator<Item = P>,
        destination: impl AsRef<Path>,
        options: &TransferOptions,
        monitor: &mut Monitor<'_>,
    ) -> Result<Vec<PathBuf>> {
        let destination = full_path(destination.as_ref())?;
        let sources: Vec<_> = sources.into_iter().map(IntoDiskPath::into_disk_path).collect::<Result<_>>()?;
        self.session.read(|disk| {
            let mut items = Vec::new();
            let mut roots = Vec::new();
            for source in &sources {
                let node = disk.state()?.get(source)?;
                let selected: Vec<_> = match node.children() {
                    Some(children) if source.is_root() => {
                        visible(children, *options).map(|(name, child)| (source.append(name), child)).collect()
                    }
                    _ => vec![(source.clone(), node)],
                };
                for (path, node) in selected {
                    let target = destination.join(host_name(path.name()));
                    roots.push(target.clone());
                    collect_nodes(node, path, target, *options, &mut items);
                }
            }

            let lengths = || items.iter().filter_map(|item| item.file.as_ref());
            let total = lengths().flatten().map(|blob| blob.length).sum();
            let mut tracker = Tracker::new(monitor, lengths().count(), total);

            fs::create_dir_all(&destination).at(&destination)?;
            let mut new_directories = Vec::new();
            for item in &items {
                tracker.check()?;
                if item.file.is_some() {
                    export_file(disk, item, *options, &mut tracker)?;
                } else if !item.target.is_dir() {
                    fs::create_dir_all(&item.target).at(&item.target)?;
                    new_directories.push(item);
                }
            }

            if options.preserve_dates {
                for item in new_directories.into_iter().rev() {
                    set_directory_dates(&item.target, item.created_on, item.modified_on)?;
                }
            }
            Ok(roots)
        })
    }
}

fn visible(children: &crate::tree::Children, options: TransferOptions) -> impl Iterator<Item = (&String, &Node)> {
    children.iter().filter(move |(_, child)| options.include_hidden || !child.attributes.hidden)
}

fn entry_name(path: &Path, name: &std::ffi::OsStr) -> Result<String> {
    let name = name.to_str().ok_or_else(|| Error::InvalidPath {
        path: path.to_string_lossy().into_owned(),
        reason: "a name must be valid Unicode text".into(),
    })?;
    DiskPath::normalize_name(name)
}

fn collect_host_entries(
    source: PathBuf,
    metadata: Metadata,
    target: DiskPath,
    options: TransferOptions,
    items: &mut Vec<ImportItem>,
    monitor: &Monitor<'_>,
) -> Result<()> {
    monitor.check()?;
    let is_directory = metadata.is_dir();
    items.push(ImportItem { source: source.clone(), metadata, target: target.clone() });
    if !is_directory {
        return Ok(());
    }

    let mut children: Vec<_> = fs::read_dir(&source).and_then(Iterator::collect).at(&source)?;
    children.sort_by_key(fs::DirEntry::file_name);
    for child in children {
        let path = child.path();
        let mut metadata = child.metadata().at(&path)?;
        if !options.include_hidden && is_hidden(&child, &metadata) {
            continue;
        }

        if metadata.is_symlink() {
            // A link to a directory can point to one of its parents, which would never end, and a broken link has no contents.
            match fs::metadata(&path) {
                Ok(content) if content.is_file() => metadata = content,
                _ => continue,
            }
        }
        // Pipes and devices have no contents to copy, and reading them could wait forever.
        if metadata.is_dir() || metadata.is_file() {
            let target = target.append(&entry_name(&path, &child.file_name())?);
            collect_host_entries(path, metadata, target, options, items, monitor)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn is_hidden(_: &fs::DirEntry, metadata: &Metadata) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 2;
    std::os::windows::fs::MetadataExt::file_attributes(metadata) & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(not(windows))]
fn is_hidden(entry: &fs::DirEntry, _: &Metadata) -> bool {
    entry.file_name().as_encoded_bytes().starts_with(b".")
}

fn import_file(
    disk: &mut OpenDisk,
    item: &ImportItem,
    options: TransferOptions,
    tracker: &mut Tracker<'_, '_>,
) -> Result<()> {
    tracker.start(item.source.to_string_lossy());
    let mut file = File::open(&item.source).at(&item.source)?;
    disk.write_file(&item.target, &mut file, options.overwrite, &mut |count| {
        tracker.advance(count as u64);
        tracker.check()
    })
    .map_err(|error| match error {
        Error::Io { path: None, source } => Error::Io { path: Some(item.source.clone()), source },
        other => other,
    })?;
    if options.preserve_dates {
        copy_dates(&item.metadata, disk.state_mut()?.get_mut(&item.target)?);
    }
    tracker.complete();
    Ok(())
}

fn collect_nodes(
    node: &Node,
    source: DiskPath,
    target: PathBuf,
    options: TransferOptions,
    items: &mut Vec<ExportItem>,
) {
    items.push(ExportItem {
        source: source.clone(),
        target: target.clone(),
        file: node.children().is_none().then(|| node.blob().cloned()),
        created_on: node.created_on,
        modified_on: node.modified_on,
    });
    for (name, child) in node.children().into_iter().flat_map(|children| visible(children, options)) {
        collect_nodes(child, source.append(name), target.join(host_name(name)), options, items);
    }
}

fn export_file(
    disk: &mut OpenDisk,
    item: &ExportItem,
    options: TransferOptions,
    tracker: &mut Tracker<'_, '_>,
) -> Result<()> {
    tracker.start(item.source.as_str());
    let target = &item.target;
    if !options.overwrite && target.symlink_metadata().is_ok() {
        return Err(Error::HostFileExists(target.clone()));
    }

    // The file only gets its final name when it is complete.
    let temporary = TemporaryFile::beside(target)?;
    let mut output = OpenOptions::new().write(true).create_new(true).open(temporary.path()).at(target)?;
    if let Some(Some(blob)) = &item.file {
        let (mut input, _guard) = disk.open_blob(blob)?;
        let mut buffer = vec![0; BUFFER_SIZE];
        loop {
            tracker.check()?;
            let count = input.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            output.write_all(&buffer[..count]).at(target)?;
            tracker.advance(count as u64);
        }
    }
    if options.preserve_dates {
        output.set_times(file_times(item.created_on, item.modified_on)).at(target)?;
    }
    drop(output);
    temporary.move_to(target, options.overwrite)?;

    let now = disk.now();
    disk.state_mut()?.get_mut(&item.source)?.accessed_on = now;
    tracker.complete();
    Ok(())
}

/// The name of an entry in the computer. Windows does not accept some of them.
fn host_name(name: &str) -> String {
    if !cfg!(windows) {
        return name.into();
    }
    let replaced = name.replace(|c: char| c.is_control() || "<>:\"|?*".contains(c), "_");
    match replaced.trim_end_matches(['.', ' ']) {
        "" => "_".into(),
        trimmed => trimmed.into(),
    }
}

fn copy_dates(source: &Metadata, target: &mut Node) {
    let to_timestamp = |time: SystemTime| Timestamp::try_from(time).ok().map(dates::round);
    let modified_on = source.modified().ok().and_then(to_timestamp);
    // Not every file system knows when a file was created.
    let created_on = source.created().ok().and_then(to_timestamp).or(modified_on);
    target.created_on = created_on.unwrap_or(target.created_on);
    target.modified_on = modified_on.unwrap_or(target.modified_on);
}

fn system_time(date: Timestamp) -> SystemTime {
    // The dates of a disk are never far enough from 1970 for the system not to have them.
    SystemTime::try_from(date).unwrap_or(SystemTime::UNIX_EPOCH)
}

fn file_times(created_on: Timestamp, modified_on: Timestamp) -> FileTimes {
    let times = FileTimes::new().set_modified(system_time(modified_on));
    #[cfg(windows)]
    let times = std::os::windows::fs::FileTimesExt::set_created(times, system_time(created_on));
    #[cfg(target_os = "macos")]
    let times = std::os::macos::fs::FileTimesExt::set_created(times, system_time(created_on));
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = created_on;
    times
}

fn set_directory_dates(path: &Path, created_on: Timestamp, modified_on: Timestamp) -> Result<()> {
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(path).and_then(|directory| directory.set_times(file_times(created_on, modified_on))).at(path)
}
