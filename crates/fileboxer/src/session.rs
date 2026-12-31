use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use jiff::Timestamp;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    ChangeKind, DiskChange, DiskHeader, DiskOptions, DiskPath, Encryption, Error, Monitor, Result,
    dates::{self, Clock},
    metadata,
    monitor::Tracker,
    storage::{
        RESERVED_LENGTH,
        allocator::{ClusterAllocator, Extent},
        blob::{Blob, BlobReader, BlobStore},
        block::Format,
        file::{DiskFile, TemporaryFile, full_path},
        security::{self, KeySlot, Salt},
        superblock::Superblock,
    },
    tree::{Describer, Node, State},
};

type Blobs = HashMap<Salt, Arc<Blob>>;
type Listener = Arc<dyn Fn(&DiskChange) + Send + Sync>;

/// The functions to call after each change, with the number that identifies each one.
#[derive(Default)]
pub(crate) struct Listeners {
    next_id: u64,
    items: Vec<(u64, Listener)>,
}

impl Listeners {
    pub fn add(&mut self, listener: Listener) -> u64 {
        self.next_id += 1;
        self.items.push((self.next_id, listener));
        self.next_id
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|(item, _)| *item != id);
    }
}

/// The contents that are being read. Their clusters cannot be used again, even if the file is deleted.
#[derive(Clone, Default)]
pub(crate) struct OpenBlobs(Arc<Mutex<BlobCounts>>);

/// The contents and the number of readers that they have.
type BlobCounts = HashMap<Salt, (Arc<Blob>, usize)>;

impl OpenBlobs {
    fn open(&self, blob: &Arc<Blob>) -> OpenBlobGuard {
        lock(&self.0).entry(blob.salt).or_insert_with(|| (blob.clone(), 0)).1 += 1;
        OpenBlobGuard { blobs: self.clone(), salt: blob.salt }
    }

    fn is_empty(&self) -> bool {
        lock(&self.0).is_empty()
    }

    fn add_to(&self, blobs: &mut Blobs) {
        for (salt, (blob, _)) in lock(&self.0).iter() {
            blobs.entry(*salt).or_insert_with(|| blob.clone());
        }
    }
}

pub(crate) struct OpenBlobGuard {
    blobs: OpenBlobs,
    salt: Salt,
}

impl Drop for OpenBlobGuard {
    fn drop(&mut self) {
        let mut blobs = lock(&self.blobs.0);
        if let Some((_, count)) = blobs.get_mut(&self.salt) {
            *count -= 1;
            if *count == 0 {
                blobs.remove(&self.salt);
            }
        }
    }
}

/// For values that are valid even if a thread stopped while it had them.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An open disk. It lets one operation run at a time, saves the changes atomically and undoes them if something fails.
pub(crate) struct Session {
    pub header: DiskHeader,
    pub is_read_only: bool,
    pub listeners: Arc<Mutex<Listeners>>,
    disk: Mutex<OpenDisk>,
}

/// What a session protects: the disk file and its state in memory.
pub(crate) struct OpenDisk {
    header: DiskHeader,
    path: PathBuf,
    /// Missing only if the file could not be opened again after replacing it.
    store: Option<BlobStore>,
    /// Missing only if the state could not be read again after a failure.
    state: Option<State>,
    pub allocator: ClusterAllocator,
    superblock: Superblock,
    metadata: Option<Blob>,
    /// The blobs that take space in the allocator.
    known: Blobs,
    open: OpenBlobs,
    block_format: Arc<Format>,
    changes: Vec<DiskChange>,
    clock: Clock,
    is_in_transaction: bool,
}

impl Session {
    pub fn create(path: &Path, options: &DiskOptions) -> Result<Self> {
        options.validate()?;
        let path = full_path(path)?;
        if !options.overwrite && path.try_exists().unwrap_or(false) {
            return Err(Error::HostFileExists(path));
        }

        let now = options.now();
        let header = DiskHeader {
            id: Uuid::from_bytes(security::random()?),
            created_on: now,
            cluster_size: options.cluster_size,
            compression: options.compression,
            encryption: options.encryption,
        };
        let header = DiskHeader { id: uuid::Builder::from_random_bytes(*header.id.as_bytes()).into_uuid(), ..header };
        let header_bytes = header.to_bytes();
        let mut master_key = None;
        let mut key = None;
        if let (true, Some(password)) = (header.is_encrypted(), &options.password) {
            let new_key = Zeroizing::new(security::random()?);
            key = Some(KeySlot::new(&new_key, password, options.key_derivation_iterations, &header_bytes)?);
            master_key = Some(new_key);
        }

        let label = options
            .label
            .clone()
            .unwrap_or_else(|| path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
        let state = State {
            label,
            owner: options.owner.clone(),
            maximum_length: options.maximum_length,
            application_data: Vec::new(),
            root: Node::new_directory(&options.owner, now),
            recycle_bin: Vec::new(),
        };

        // The disk only gets its final name when it is complete.
        let temporary = TemporaryFile::beside(&path)?;
        let file = DiskFile::create_new(temporary.path())?;
        file.set_len(RESERVED_LENGTH)?;
        file.write(0, &header_bytes)?;
        let mut disk = OpenDisk::new(file, header, master_key.clone(), options.clock.clone());
        disk.superblock.key = key;
        disk.state = Some(state);
        disk.commit()?;
        drop(disk);
        temporary.move_to(&path, options.overwrite)?;
        Self::open_file(DiskFile::open(&path, false)?, master_key, None, options.clock.clone())
    }

    pub fn open(path: &Path, password: Option<&str>, read_only: bool, clock: Clock) -> Result<Self> {
        Self::open_file(DiskFile::open(path, read_only)?, None, password, clock)
    }

    fn open_file(
        file: DiskFile,
        master_key: Option<security::Key>,
        password: Option<&str>,
        clock: Clock,
    ) -> Result<Self> {
        let header = DiskHeader::read(&file)?;
        let superblock = Superblock::read_current(&file)?;
        let master_key = match (header.encryption, master_key) {
            (Encryption::None, _) => None,
            (_, Some(key)) => Some(key),
            (_, None) => {
                let slot = superblock.key.as_ref().ok_or_else(security::missing_key)?;
                Some(slot.unwrap(password, &header.to_bytes())?)
            }
        };

        let is_read_only = file.is_read_only();
        let mut disk = OpenDisk::new(file, header.clone(), master_key, clock);
        disk.superblock = superblock;
        disk.load()?;
        Ok(Self { header, is_read_only, listeners: Arc::default(), disk: Mutex::new(disk) })
    }

    fn lock(&self) -> MutexGuard<'_, OpenDisk> {
        self.disk.lock().unwrap_or_else(|poisoned| {
            // A function of the application failed in the middle of an operation, so its changes are undone.
            let mut disk = poisoned.into_inner();
            self.disk.clear_poison();
            disk.is_in_transaction = false;
            disk.roll_back();
            disk
        })
    }

    /// Runs an operation that does not change what is saved.
    pub fn read<T>(&self, operation: impl FnOnce(&mut OpenDisk) -> Result<T>) -> Result<T> {
        operation(&mut self.lock())
    }

    /// Runs an operation and saves its changes, or undoes everything if it fails.
    pub fn change<T>(&self, operation: impl FnOnce(&mut OpenDisk) -> Result<T>) -> Result<T> {
        self.ensure_writable()?;
        let mut disk = self.lock();
        if disk.is_in_transaction {
            return operation(&mut disk);
        }

        let result = operation(&mut disk).and_then(|value| disk.commit().map(|()| value));
        if result.is_err() {
            disk.roll_back();
        }
        self.notify(disk);
        result
    }

    pub fn begin_transaction(&self) -> Result<()> {
        self.ensure_writable()?;
        let mut disk = self.lock();
        if disk.is_in_transaction {
            return Err(Error::InvalidOperation("A transaction is already in progress.".into()));
        }
        disk.is_in_transaction = true;
        Ok(())
    }

    pub fn end_transaction(&self, commit: bool) -> Result<()> {
        let mut disk = self.lock();
        if !std::mem::take(&mut disk.is_in_transaction) {
            return if commit {
                Err(Error::InvalidOperation("The transaction was already undone.".into()))
            } else {
                Ok(())
            };
        }

        let result = if commit { disk.commit() } else { Ok(()) };
        if !commit || result.is_err() {
            disk.roll_back();
        }
        self.notify(disk);
        result
    }

    pub fn change_password(&self, current: &str, new: &str) -> Result<()> {
        self.ensure_writable()?;
        let mut disk = self.lock();
        disk.ensure_no_transaction()?;
        let result = disk.change_password(current, new);
        if result.is_err() {
            disk.roll_back();
        }
        result
    }

    pub fn defragment(&self, monitor: &mut Monitor<'_>) -> Result<()> {
        self.ensure_writable()?;
        let mut disk = self.lock();
        disk.ensure_no_transaction()?;
        if !disk.open.is_empty() {
            return Err(Error::InvalidOperation(
                "The virtual disk cannot be defragmented while its files are being read.".into(),
            ));
        }

        let result = disk.defragment(monitor);
        if result.is_err() {
            if disk.store.as_ref().is_none_or(|store| store.file.path() != disk.path) {
                disk.reopen();
            }
            disk.roll_back();
        }
        result
    }

    fn ensure_writable(&self) -> Result<()> {
        if self.is_read_only {
            return Err(Error::InvalidOperation("The virtual disk was opened as read-only.".into()));
        }
        Ok(())
    }

    /// Reports the saved changes, after unlocking the disk so that it can be used.
    fn notify(&self, mut disk: MutexGuard<'_, OpenDisk>) {
        let changes = std::mem::take(&mut disk.changes);
        drop(disk);
        if changes.is_empty() {
            return;
        }

        let listeners: Vec<_> = lock(&self.listeners).items.iter().map(|(_, listener)| listener.clone()).collect();
        for change in &changes {
            listeners.iter().for_each(|listener| listener(change));
        }
    }
}

fn unusable() -> Error {
    Error::InvalidOperation("The virtual disk is no longer usable after a failure.".into())
}

impl OpenDisk {
    fn new(file: DiskFile, header: DiskHeader, master_key: Option<security::Key>, clock: Clock) -> Self {
        let format = Arc::new(Format { compression: header.compression, encryption: header.encryption, master_key });
        Self {
            path: file.path().to_owned(),
            store: Some(BlobStore {
                file: Arc::new(file),
                format: format.clone(),
                cluster_size: header.cluster_size.bytes(),
            }),
            header,
            state: None,
            allocator: ClusterAllocator::default(),
            superblock: Superblock::default(),
            metadata: None,
            known: Blobs::new(),
            open: OpenBlobs::default(),
            block_format: format,
            changes: Vec::new(),
            clock,
            is_in_transaction: false,
        }
    }

    pub fn now(&self) -> Timestamp {
        dates::round((self.clock)())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn state(&self) -> Result<&State> {
        self.state.as_ref().ok_or_else(unusable)
    }

    pub fn state_mut(&mut self) -> Result<&mut State> {
        self.state.as_mut().ok_or_else(unusable)
    }

    fn store(&self) -> Result<&BlobStore> {
        self.store.as_ref().ok_or_else(unusable)
    }

    pub fn file(&self) -> Result<&DiskFile> {
        Ok(&self.store()?.file)
    }

    pub fn describer(&self) -> Describer {
        Describer { cluster_size: self.header.cluster_size.bytes(), is_encrypted: self.header.is_encrypted() }
    }

    pub fn ensure_no_transaction(&self) -> Result<()> {
        if self.is_in_transaction {
            return Err(Error::InvalidOperation("This operation is not possible during a transaction.".into()));
        }
        Ok(())
    }

    /// Notes a change, to be reported after it is saved.
    pub fn report(&mut self, kind: ChangeKind, path: DiskPath, new_path: Option<DiskPath>) {
        self.changes.push(DiskChange { kind, path, new_path });
    }

    pub fn write_blob(
        &mut self,
        source: &mut dyn Read,
        on_block: &mut dyn FnMut(usize) -> Result<()>,
    ) -> Result<Option<Arc<Blob>>> {
        let maximum_length = self.state()?.maximum_length;
        let store = self.store.as_ref().ok_or_else(unusable)?;
        let blob = store.write(source, &mut self.allocator, maximum_length, on_block)?.map(Arc::new);
        if let Some(blob) = &blob {
            // If it is replaced in the same transaction, the commit knows that its space is free.
            self.known.insert(blob.salt, blob.clone());
        }
        Ok(blob)
    }

    pub fn open_blob(&self, blob: &Arc<Blob>) -> Result<(BlobReader, OpenBlobGuard)> {
        let guard = self.open.open(blob);
        Ok((BlobReader::new(self.store()?.clone(), blob.clone())?, guard))
    }

    pub fn format(&mut self) -> Result<()> {
        self.ensure_no_transaction()?;
        let now = self.now();
        let state = self.state_mut()?;
        state.root = Node::new_directory(&state.owner, now);
        state.recycle_bin.clear();
        self.report(ChangeKind::Formatted, DiskPath::root(), None);
        Ok(())
    }

    /// Reads the saved state.
    fn load(&mut self) -> Result<()> {
        let no_file_system = || Error::Corrupted("The virtual disk has no valid file system.".into());
        let store = self.store()?;
        let positive = |value: i64| u64::try_from(value).ok().filter(|value| *value > 0).ok_or_else(no_file_system);
        let superblock = &self.superblock;
        let extent = Extent {
            start: u64::try_from(superblock.metadata_start).map_err(|_| no_file_system())?,
            count: positive(superblock.metadata_clusters)?,
        };
        let blob = |extents| -> Result<Blob> {
            Ok(Blob {
                salt: superblock.metadata_salt,
                length: positive(superblock.metadata_length)?,
                stored_length: positive(superblock.metadata_stored_length)?,
                is_compressed: false,
                extents,
            })
        };

        let mut data = Vec::new();
        BlobReader::new(store.clone(), Arc::new(blob(vec![extent])?))?.read_to_end(&mut data)?;
        let state = metadata::read(&data)?;
        let mut known = state.blobs();
        self.open.add_to(&mut known);
        let allocator =
            ClusterAllocator::new(known.values().flat_map(|blob| blob.extents.iter().copied()).chain([extent]))?;
        if store.offset(allocator.end()) > store.file.len()? {
            return Err(Error::Corrupted("The virtual disk file is truncated.".into()));
        }

        self.metadata = Some(blob(vec![extent])?);
        self.state = Some(state);
        self.known = known;
        self.allocator = allocator;
        Ok(())
    }

    /// Saves the state in free clusters, and then switches to it by writing a small block. If it is interrupted at any point, the
    /// disk has the previous state or the new one, never something in between.
    fn commit(&mut self) -> Result<()> {
        let mut live = self.state()?.blobs();
        self.open.add_to(&mut live);
        for (_, unused) in self.known.iter().filter(|(salt, _)| !live.contains_key(*salt)) {
            self.allocator.release(&unused.extents);
        }

        let data = metadata::write(self.state()?);
        let store = self.store.as_ref().ok_or_else(unusable)?;
        let metadata = store.write_contiguous(&data, &mut self.allocator)?;
        if let Some(previous) = &self.metadata {
            self.allocator.release(&previous.extents);
        }

        store.file.flush()?;
        let number = |value: u64| i64::try_from(value).map_err(|_| Error::damaged_file_system());
        let superblock = Superblock {
            sequence: self.superblock.sequence + 1,
            metadata_start: number(metadata.extents[0].start)?,
            metadata_clusters: number(metadata.extents[0].count)?,
            metadata_length: number(metadata.length)?,
            metadata_stored_length: number(metadata.stored_length)?,
            metadata_salt: metadata.salt,
            key: self.superblock.key.clone(),
        };
        superblock.write(&store.file)?;
        store.file.flush()?;

        self.superblock = superblock;
        self.metadata = Some(metadata);
        self.known = live;
        self.allocator.complete_commit();
        let length = store.offset(self.allocator.end());
        if store.file.len()? > length {
            store.file.set_len(length)?;
        }
        Ok(())
    }

    /// Opens the disk file again, after a failure while replacing it.
    fn reopen(&mut self) {
        self.store = None;
        if let Ok(file) = DiskFile::open(&self.path, false) {
            self.store = Some(BlobStore {
                file: Arc::new(file),
                format: self.block_format.clone(),
                cluster_size: self.header.cluster_size.bytes(),
            });
        }
    }

    /// Goes back to the saved state. If it cannot be read, the disk is no longer usable.
    fn roll_back(&mut self) {
        self.changes.clear();
        self.state = None;
        if let Ok(superblock) = self.file().and_then(Superblock::read_current) {
            self.superblock = superblock;
            // The original error is the one that matters, and the next operation says that the disk is not usable.
            let _ = self.load();
        }
    }

    fn change_password(&mut self, current: &str, new: &str) -> Result<()> {
        let Some(slot) = &self.superblock.key else {
            return Err(Error::InvalidOperation("The virtual disk is not encrypted.".into()));
        };
        if new.is_empty() {
            return Err(Error::InvalidPassword { missing: true, message: "The new password cannot be empty.".into() });
        }

        let header = self.header.to_bytes();
        let master_key = slot.unwrap(Some(current), &header)?;
        let iterations = slot.iterations.max(security::DEFAULT_ITERATIONS);
        self.superblock.key = Some(KeySlot::new(&master_key, new, iterations, &header)?);
        // Both superblocks must be replaced, or the previous password would still work with the older one.
        self.commit()?;
        self.commit()
    }

    /// Writes the disk again with each blob in one piece, and without free space.
    fn defragment(&mut self, monitor: &mut Monitor<'_>) -> Result<()> {
        let source = self.store()?.clone();
        let path = self.path.clone();
        let temporary = TemporaryFile::beside(&path)?;
        let target = DiskFile::create_new(temporary.path())?;
        target.set_len(RESERVED_LENGTH)?;
        target.write(0, &self.header.to_bytes())?;

        let blobs = self.state()?.blobs();
        let sizes = blobs.values().map(|blob| blob.cluster_count() * source.cluster_size);
        let mut tracker = Tracker::new(monitor, 1, sizes.sum());
        tracker.start(path.to_string_lossy());
        let mut allocator = ClusterAllocator::default();
        let mut moved = Blobs::new();
        for (salt, blob) in &blobs {
            let extent = source.copy_to(blob, &target, &mut allocator, &|| tracker.check())?;
            tracker.advance(extent.count * source.cluster_size);
            moved.insert(
                *salt,
                Arc::new(Blob {
                    salt: *salt,
                    length: blob.length,
                    stored_length: blob.stored_length,
                    is_compressed: blob.is_compressed,
                    extents: vec![extent],
                }),
            );
        }

        self.state_mut()?.visit_blobs_mut(&mut |blob| *blob = moved[&blob.salt].clone());
        self.allocator = allocator;
        self.known = moved;
        self.metadata = None;
        self.store = Some(BlobStore { file: Arc::new(target), ..source.clone() });
        self.commit()?;
        temporary.copy_permissions_from(&path)?;

        // Both files must be closed before one replaces the other.
        self.store = None;
        let BlobStore { file, format, cluster_size } = source;
        drop(file);
        temporary.move_to(&path, true)?;
        let file = Arc::new(DiskFile::open(&path, false)?);
        self.store = Some(BlobStore { file, format, cluster_size });
        tracker.complete();
        Ok(())
    }
}
