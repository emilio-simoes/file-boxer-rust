use std::{
    fmt,
    path::Path,
    sync::{Arc, Mutex},
};

use jiff::Timestamp;

use crate::{
    ClusterSize, Compression, DiskChange, DiskHeader, DiskInfo, Encryption, Error, Files, Finder, Maintenance,
    RecycleBin, Result, Transfer,
    dates::{self, Clock},
    metadata::MAXIMUM_APPLICATION_DATA_LENGTH,
    session::{Listeners, Session, lock},
    storage::{RESERVED_LENGTH, file::DiskFile, header, security},
};

/// The options of a new disk. The algorithms and the size of the clusters cannot be changed later.
///
/// ```
/// use fileboxer::{Compression, DiskOptions, Encryption};
///
/// let options = DiskOptions {
///     label: Some("Private".into()),
///     compression: Compression::Zstandard,
///     encryption: Encryption::Aes256Gcm,
///     password: Some("correct horse battery staple".into()),
///     ..DiskOptions::default()
/// };
/// ```
#[derive(Clone)]
pub struct DiskOptions {
    /// The label. The default is the name of the file, without the extension.
    pub label: Option<String>,
    /// The owner, given to every new entry. The default is empty.
    pub owner: String,
    /// The size of the clusters. The default is 4 KB.
    pub cluster_size: ClusterSize,
    /// The compression algorithm. The default is none.
    pub compression: Compression,
    /// The encryption algorithm. The default is none.
    pub encryption: Encryption,
    /// The password, needed only if the disk is encrypted. There is no way to recover a lost one.
    pub password: Option<String>,
    /// How many times the password is processed to get its key: more is slower to open, and slower to guess.
    pub key_derivation_iterations: u32,
    /// The maximum length of the disk file, in bytes. The default is 2 GB. The file only takes the space that it needs.
    pub maximum_length: u64,
    /// Whether an existing file is replaced. The default is to fail.
    pub overwrite: bool,
    /// The source of the current date, which can be another one in tests.
    pub clock: Clock,
}

impl DiskOptions {
    /// The maximum length of a disk, when it is not chosen.
    pub const DEFAULT_MAXIMUM_LENGTH: u64 = 2 * 1024 * 1024 * 1024;
    /// The smallest value that the maximum length can have.
    pub const MINIMUM_MAXIMUM_LENGTH: u64 = 64 * 1024;

    pub(crate) fn now(&self) -> Timestamp {
        dates::round((self.clock)())
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let has_password = self.password.as_ref().is_some_and(|password| !password.is_empty());
        if self.encryption != Encryption::None && !has_password {
            return Err(Error::InvalidPassword {
                missing: true,
                message: "An encrypted virtual disk needs a password.".into(),
            });
        }
        if self.encryption == Encryption::None && has_password {
            return Err(Error::InvalidArgument(
                "A password was provided, but the virtual disk is not encrypted.".into(),
            ));
        }
        let iterations = security::MINIMUM_ITERATIONS..=security::MAXIMUM_ITERATIONS;
        if !iterations.contains(&self.key_derivation_iterations) {
            return Err(Error::InvalidArgument(format!(
                "The number of iterations must be between {} and {}.",
                iterations.start(),
                iterations.end()
            )));
        }
        ensure_valid_maximum(self.maximum_length, Self::MINIMUM_MAXIMUM_LENGTH)
    }
}

fn ensure_valid_maximum(maximum: u64, minimum: u64) -> Result<()> {
    if maximum < minimum || i64::try_from(maximum).is_err() {
        return Err(Error::InvalidArgument(format!("The maximum size cannot be less than {minimum} bytes.")));
    }
    Ok(())
}

impl Default for DiskOptions {
    fn default() -> Self {
        Self {
            label: None,
            owner: String::new(),
            cluster_size: ClusterSize::default(),
            compression: Compression::default(),
            encryption: Encryption::default(),
            password: None,
            key_derivation_iterations: security::DEFAULT_ITERATIONS,
            maximum_length: Self::DEFAULT_MAXIMUM_LENGTH,
            overwrite: false,
            clock: Arc::new(Timestamp::now),
        }
    }
}

/// The password is not included, so it is not written to logs by accident.
impl fmt::Debug for DiskOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiskOptions")
            .field("label", &self.label)
            .field("cluster_size", &self.cluster_size)
            .field("compression", &self.compression)
            .field("encryption", &self.encryption)
            .field("maximum_length", &self.maximum_length)
            .finish_non_exhaustive()
    }
}

/// A file that contains a file system. It is locked while it is open, and closed when it is dropped.
///
/// The operations are in groups: [`files`](Self::files), [`transfer`](Self::transfer), [`finder`](Self::finder),
/// [`recycle_bin`](Self::recycle_bin) and [`maintenance`](Self::maintenance).
///
/// It can be shared between threads, for example in an [`Arc`]. Operations run one at a time, except reading from a
/// [`FileReader`](crate::FileReader).
///
/// ```
/// use fileboxer::VirtualDisk;
/// # let directory = tempfile::tempdir()?;
/// # let path = directory.path().join("notes.fbox");
///
/// let disk = VirtualDisk::create(&path, &Default::default())?;
/// disk.files().write("/Notes/today.txt", "Remember the milk".as_bytes())?;
/// drop(disk);
///
/// let disk = VirtualDisk::open(&path, None)?;
/// assert_eq!(disk.files().read_to_string("/Notes/today.txt")?, "Remember the milk");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct VirtualDisk {
    session: Session,
}

impl VirtualDisk {
    /// The usual extension of the disk files, without the dot.
    pub const FILE_EXTENSION: &'static str = "fbox";
    /// The maximum length of the [`application_data`](Self::application_data), in bytes.
    pub const MAXIMUM_APPLICATION_DATA_LENGTH: usize = MAXIMUM_APPLICATION_DATA_LENGTH;

    /// Creates a disk and opens it.
    ///
    /// # Errors
    /// [`Error::HostFileExists`] if the file exists and the options do not replace it, [`Error::InvalidPassword`] if the disk is
    /// encrypted without a password, [`Error::InvalidArgument`] if an option is not valid, or [`Error::Io`].
    pub fn create(path: impl AsRef<Path>, options: &DiskOptions) -> Result<Self> {
        Ok(Self { session: Session::create(path.as_ref(), options)? })
    }

    /// Opens a disk to read and change it. Nothing else can open it at the same time.
    ///
    /// # Errors
    /// - [`Error::InvalidPassword`] if the disk is encrypted and the password is wrong or missing.
    /// - [`Error::InvalidFormat`] if the file is not a disk.
    /// - [`Error::UnsupportedVersion`] if it was created by a later version.
    /// - [`Error::Corrupted`] if it is damaged.
    /// - [`Error::InUse`] if it is open in another place.
    /// - [`Error::Io`] if the file cannot be opened.
    pub fn open(path: impl AsRef<Path>, password: Option<&str>) -> Result<Self> {
        Self::open_with(path, password, false, Arc::new(Timestamp::now))
    }

    /// Opens a disk only to read it. Others can read it at the same time.
    ///
    /// # Errors
    /// The same as [`open`](Self::open).
    pub fn open_read_only(path: impl AsRef<Path>, password: Option<&str>) -> Result<Self> {
        Self::open_with(path, password, true, Arc::new(Timestamp::now))
    }

    /// Opens a disk with another source for the current date, which is useful in tests.
    ///
    /// # Errors
    /// The same as [`open`](Self::open).
    pub fn open_with(path: impl AsRef<Path>, password: Option<&str>, read_only: bool, clock: Clock) -> Result<Self> {
        Ok(Self { session: Session::open(path.as_ref(), password, read_only, clock)? })
    }

    /// Reads what can be known about a disk without its password, such as whether it is encrypted.
    ///
    /// # Errors
    /// The same as [`open`](Self::open), except the ones about the password.
    pub fn read_header(path: impl AsRef<Path>) -> Result<DiskHeader> {
        DiskHeader::read(&DiskFile::open(path.as_ref(), true)?)
    }

    /// The files and directories.
    #[must_use]
    pub fn files(&self) -> Files<'_> {
        Files { session: &self.session }
    }

    /// The deleted entries that can still be restored.
    #[must_use]
    pub fn recycle_bin(&self) -> RecycleBin<'_> {
        RecycleBin { session: &self.session }
    }

    /// Copies files from and to the computer.
    #[must_use]
    pub fn transfer(&self) -> Transfer<'_> {
        Transfer { session: &self.session }
    }

    /// Searches the files and directories.
    #[must_use]
    pub fn finder(&self) -> Finder<'_> {
        Finder { session: &self.session }
    }

    /// Defragments, verifies, formats and backs up.
    #[must_use]
    pub fn maintenance(&self) -> Maintenance<'_> {
        Maintenance { session: &self.session }
    }

    /// Whether the disk was opened only to read it.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.session.is_read_only
    }

    /// The properties of the disk.
    ///
    /// # Errors
    /// Only if the disk is no longer usable after a failure.
    #[allow(clippy::cast_precision_loss)]
    pub fn info(&self) -> Result<DiskInfo> {
        let header = &self.session.header;
        self.session.read(|disk| {
            let state = disk.state()?;
            let blobs = state.blobs();
            let divided = blobs.values().filter(|blob| blob.extents.len() > 1).count();
            Ok(DiskInfo {
                id: header.id,
                label: state.label.clone(),
                owner: state.owner.clone(),
                location: disk.path().to_owned(),
                created_on: header.created_on,
                version: header::VERSION,
                cluster_size: header.cluster_size,
                compression: header.compression,
                encryption: header.encryption,
                length: disk.file()?.len()?,
                maximum_length: state.maximum_length,
                used_space: RESERVED_LENGTH + disk.allocator.used() * header.cluster_size.bytes(),
                fragmentation: divided as f64 / blobs.len().max(1) as f64,
            })
        })
    }

    /// Changes the label.
    ///
    /// # Errors
    /// Only if the change cannot be saved.
    pub fn set_label(&self, label: &str) -> Result<()> {
        self.session.change(|disk| {
            disk.state_mut()?.label = label.into();
            Ok(())
        })
    }

    /// Changes the maximum length of the disk file, in bytes.
    ///
    /// # Errors
    /// [`Error::InvalidArgument`] if it is less than the space in use, or than [`DiskOptions::MINIMUM_MAXIMUM_LENGTH`].
    pub fn set_maximum_length(&self, maximum_length: u64) -> Result<()> {
        ensure_valid_maximum(maximum_length, self.info()?.used_space.max(DiskOptions::MINIMUM_MAXIMUM_LENGTH))?;
        self.session.change(|disk| {
            disk.state_mut()?.maximum_length = maximum_length;
            Ok(())
        })
    }

    /// A small piece of data that applications can keep in the disk, for example their settings. It is encrypted with the rest.
    ///
    /// # Errors
    /// Only if the disk is no longer usable after a failure.
    pub fn application_data(&self) -> Result<Vec<u8>> {
        self.session.read(|disk| Ok(disk.state()?.application_data.clone()))
    }

    /// Replaces the [`application_data`](Self::application_data).
    ///
    /// # Errors
    /// [`Error::InvalidArgument`] if it has more than [`MAXIMUM_APPLICATION_DATA_LENGTH`](Self::MAXIMUM_APPLICATION_DATA_LENGTH)
    /// bytes.
    pub fn set_application_data(&self, data: &[u8]) -> Result<()> {
        if data.len() > MAXIMUM_APPLICATION_DATA_LENGTH {
            return Err(Error::InvalidArgument(format!(
                "The application data cannot have more than {MAXIMUM_APPLICATION_DATA_LENGTH} bytes."
            )));
        }
        self.session.change(|disk| {
            disk.state_mut()?.application_data = data.to_vec();
            Ok(())
        })
    }

    /// Changes the password of an encrypted disk. It is quick, because the contents are not encrypted again.
    ///
    /// Copies and backups made before still open with the previous password.
    ///
    /// # Errors
    /// [`Error::InvalidPassword`] if the current one is wrong or the new one is empty, or [`Error::InvalidOperation`] if the disk is
    /// not encrypted or during a transaction.
    pub fn change_password(&self, current: &str, new: &str) -> Result<()> {
        self.session.change_password(current, new)
    }

    /// Starts a group of changes that are saved together, or not at all.
    ///
    /// Until it ends, the changes made by any thread are part of it. It is also much faster than saving many small changes one by one.
    ///
    /// ```
    /// # let directory = tempfile::tempdir()?;
    /// # let disk = fileboxer::VirtualDisk::create(directory.path().join("a.fbox"), &Default::default())?;
    /// # disk.files().write("/Notes/today.txt", "Remember the milk".as_bytes())?;
    /// let transaction = disk.begin_transaction()?;
    /// disk.files().copy("/Notes", "/Archive", false)?;
    /// disk.files().rename("/Notes/today.txt", "yesterday.txt")?;
    /// transaction.commit()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InvalidOperation`] if there is already a transaction, or if the disk is read-only.
    pub fn begin_transaction(&self) -> Result<Transaction<'_>> {
        self.session.begin_transaction()?;
        Ok(Transaction { session: Some(&self.session) })
    }

    /// Calls a function after each change is saved, until the subscription is dropped.
    ///
    /// It is called by the thread that made the change, and it can use the disk.
    pub fn subscribe(&self, listener: impl Fn(&DiskChange) + Send + Sync + 'static) -> Subscription {
        let listeners = self.session.listeners.clone();
        let id = lock(&listeners).add(Arc::new(listener));
        Subscription { listeners, id }
    }
}

impl fmt::Debug for VirtualDisk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VirtualDisk").field("header", &self.session.header).finish_non_exhaustive()
    }
}

/// A group of changes. If it is dropped without calling [`commit`](Self::commit), they are undone.
///
/// See [`VirtualDisk::begin_transaction`].
#[must_use = "the changes are undone when the transaction is dropped"]
pub struct Transaction<'a> {
    session: Option<&'a Session>,
}

impl Transaction<'_> {
    /// Saves the changes.
    ///
    /// # Errors
    /// If they cannot be saved, they are all undone.
    pub fn commit(mut self) -> Result<()> {
        self.session.take().map_or(Ok(()), |session| session.end_transaction(true))
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            // Undoing the changes cannot fail in a way that the caller could solve.
            let _ = session.end_transaction(false);
        }
    }
}

impl fmt::Debug for Transaction<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transaction").finish_non_exhaustive()
    }
}

/// Stops the calls to a function when it is dropped. See [`VirtualDisk::subscribe`].
#[must_use = "the function is no longer called when the subscription is dropped"]
pub struct Subscription {
    listeners: Arc<Mutex<Listeners>>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        lock(&self.listeners).remove(self.id);
    }
}

impl fmt::Debug for Subscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Subscription").field("id", &self.id).finish_non_exhaustive()
    }
}
