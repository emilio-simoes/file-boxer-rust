use std::{fmt, path::PathBuf};

use jiff::Timestamp;
use uuid::Uuid;

use crate::DiskPath;

/// The size of the storage unit of a disk. A file takes at least one cluster, so small clusters waste less space with small files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u32)]
pub enum ClusterSize {
    /// 512 bytes.
    ExtraSmall = 512,
    /// 1 KB.
    Small = 1024,
    /// 2 KB.
    Medium = 2048,
    /// 4 KB, which suits most disks.
    #[default]
    Default = 4096,
    /// 8 KB.
    Large = 8192,
    /// 16 KB.
    ExtraLarge = 16384,
    /// 32 KB.
    Fat32 = 32768,
}

impl ClusterSize {
    /// Every size, from the smallest to the largest.
    pub const ALL: [Self; 7] =
        [Self::ExtraSmall, Self::Small, Self::Medium, Self::Default, Self::Large, Self::ExtraLarge, Self::Fat32];

    /// The number of bytes of a cluster.
    #[must_use]
    pub fn bytes(self) -> u64 {
        u64::from(self as u32)
    }

    pub(crate) fn from_bytes(bytes: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|size| *size as u32 == bytes)
    }
}

/// How the contents of a disk are compressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Compression {
    /// The contents are stored as they are.
    #[default]
    None = 0,
    /// Zstandard, which is fast and compresses well.
    Zstandard = 1,
    /// Brotli, which is slower and compresses text a little better.
    Brotli = 2,
}

impl Compression {
    /// Every algorithm.
    pub const ALL: [Self; 3] = [Self::None, Self::Zstandard, Self::Brotli];

    pub(crate) fn from_byte(value: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|item| *item as u8 == value)
    }
}

/// How the contents, names and dates of a disk are encrypted. Both algorithms also notice any change made without the password.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Encryption {
    /// Anybody can read the disk.
    #[default]
    None = 0,
    /// AES-256-GCM, the fastest on processors with AES instructions, which are most of them.
    Aes256Gcm = 1,
    /// ChaCha20-Poly1305, which is fast on any processor.
    ChaCha20Poly1305 = 2,
}

impl Encryption {
    /// Every algorithm.
    pub const ALL: [Self; 3] = [Self::None, Self::Aes256Gcm, Self::ChaCha20Poly1305];

    pub(crate) fn from_byte(value: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|item| *item as u8 == value)
    }
}

/// The attributes of a file or directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attributes {
    /// The entry cannot be replaced or deleted, unless it is forced.
    pub read_only: bool,
    /// The entry is only listed when hidden entries are asked for.
    pub hidden: bool,
}

impl Attributes {
    pub(crate) fn from_byte(value: u8) -> Self {
        Self { read_only: value & 1 != 0, hidden: value & 2 != 0 }
    }

    pub(crate) fn to_byte(self) -> u8 {
        u8::from(self.read_only) | u8::from(self.hidden) << 1
    }
}

impl fmt::Display for Attributes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match (self.read_only, self.hidden) {
            (false, false) => "None",
            (true, false) => "ReadOnly",
            (false, true) => "Hidden",
            (true, true) => "ReadOnly, Hidden",
        })
    }
}

/// Whether an entry is a file or a directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A file.
    File,
    /// A directory.
    Directory,
}

/// A file or directory of a virtual disk, as it was when it was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Entry {
    /// The path of the entry.
    pub path: DiskPath,
    /// The attributes.
    pub attributes: Attributes,
    /// The owner, which is the one of the disk when the entry was created.
    pub owner: String,
    /// When it was created.
    pub created_on: Timestamp,
    /// When it was last changed.
    pub modified_on: Timestamp,
    /// When it was last read or changed.
    pub accessed_on: Timestamp,
    /// What only files or only directories have.
    pub details: EntryDetails,
}

/// The information that depends on the kind of an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntryDetails {
    /// The details of a file.
    #[non_exhaustive]
    File {
        /// The length of the contents, in bytes.
        length: u64,
        /// The space that the contents take in the disk, in bytes. Copies of a file share it.
        size_on_disk: u64,
        /// Whether any part of the contents is compressed.
        is_compressed: bool,
        /// Whether the contents are encrypted.
        is_encrypted: bool,
    },
    /// The details of a directory. They do not include the contents of its subdirectories.
    #[non_exhaustive]
    Directory {
        /// The number of files.
        file_count: usize,
        /// The number of subdirectories.
        directory_count: usize,
    },
}

impl Entry {
    /// The name of the entry, which is the last part of its path.
    #[must_use]
    pub fn name(&self) -> &str {
        self.path.name()
    }

    /// Whether it is a file or a directory.
    #[must_use]
    pub fn kind(&self) -> EntryKind {
        match self.details {
            EntryDetails::File { .. } => EntryKind::File,
            EntryDetails::Directory { .. } => EntryKind::Directory,
        }
    }

    /// Whether it is a file.
    #[must_use]
    pub fn is_file(&self) -> bool {
        self.kind() == EntryKind::File
    }

    /// Whether it is a directory.
    #[must_use]
    pub fn is_directory(&self) -> bool {
        self.kind() == EntryKind::Directory
    }

    /// The length of a file, in bytes, or `None` for a directory.
    #[must_use]
    pub fn length(&self) -> Option<u64> {
        match self.details {
            EntryDetails::File { length, .. } => Some(length),
            EntryDetails::Directory { .. } => None,
        }
    }

    /// The space that a file takes in the disk, in bytes, or `None` for a directory.
    #[must_use]
    pub fn size_on_disk(&self) -> Option<u64> {
        match self.details {
            EntryDetails::File { size_on_disk, .. } => Some(size_on_disk),
            EntryDetails::Directory { .. } => None,
        }
    }

    /// Whether it is a file with compressed contents.
    #[must_use]
    pub fn is_compressed(&self) -> bool {
        matches!(self.details, EntryDetails::File { is_compressed: true, .. })
    }

    /// Whether it is a file with encrypted contents.
    #[must_use]
    pub fn is_encrypted(&self) -> bool {
        matches!(self.details, EntryDetails::File { is_encrypted: true, .. })
    }
}

/// The totals of the contents of a directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DirectoryStatistics {
    /// The number of files.
    pub files: usize,
    /// The number of directories, without the one that was measured.
    pub directories: usize,
    /// The total length of the files, in bytes.
    pub length: u64,
    /// The space that they take in the disk, in bytes. Contents shared by several files count once.
    pub size_on_disk: u64,
}

/// A file or directory in the recycle bin.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RecycledEntry {
    /// The identifier, used to restore or delete it.
    pub id: Uuid,
    /// The entry as it was when it was recycled, with its original path.
    pub entry: Entry,
    /// When it was recycled.
    pub recycled_on: Timestamp,
    /// The length of the file, or the total length of the files in the directory, in bytes.
    pub length: u64,
}

impl RecycledEntry {
    /// The path that the entry had, where it is restored by default.
    #[must_use]
    pub fn original_path(&self) -> &DiskPath {
        &self.entry.path
    }
}

/// The properties of an open disk.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DiskInfo {
    /// The identifier, which never changes.
    pub id: Uuid,
    /// The label.
    pub label: String,
    /// The owner, given to new entries.
    pub owner: String,
    /// The full path of the disk file.
    pub location: PathBuf,
    /// When the disk was created.
    pub created_on: Timestamp,
    /// The version of the format.
    pub version: u16,
    /// The size of the clusters.
    pub cluster_size: ClusterSize,
    /// The compression algorithm.
    pub compression: Compression,
    /// The encryption algorithm.
    pub encryption: Encryption,
    /// The current length of the disk file, in bytes.
    pub length: u64,
    /// The maximum length of the disk file, in bytes.
    pub maximum_length: u64,
    /// The space in use, in bytes, including what the disk needs for itself.
    pub used_space: u64,
    /// The part of the files that is stored in more than one piece, from 0 to 1.
    pub fragmentation: f64,
}

impl DiskInfo {
    /// The space that is still available, in bytes.
    #[must_use]
    pub fn free_space(&self) -> u64 {
        self.maximum_length.saturating_sub(self.used_space)
    }

    /// Whether the disk compresses its contents.
    #[must_use]
    pub fn is_compressed(&self) -> bool {
        self.compression != Compression::None
    }

    /// Whether the disk needs a password.
    #[must_use]
    pub fn is_encrypted(&self) -> bool {
        self.encryption != Encryption::None
    }
}

/// What can be known about a disk without its password.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiskHeader {
    /// The identifier, which never changes.
    pub id: Uuid,
    /// When the disk was created.
    pub created_on: Timestamp,
    /// The size of the clusters.
    pub cluster_size: ClusterSize,
    /// The compression algorithm.
    pub compression: Compression,
    /// The encryption algorithm.
    pub encryption: Encryption,
}

impl DiskHeader {
    /// Whether the disk needs a password.
    #[must_use]
    pub fn is_encrypted(&self) -> bool {
        self.encryption != Encryption::None
    }
}

/// What happened to a disk. See [`VirtualDisk::subscribe`](crate::VirtualDisk::subscribe).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChangeKind {
    /// An entry was created.
    Created,
    /// The contents, attributes or dates of an entry changed.
    Modified,
    /// An entry was permanently deleted.
    Deleted,
    /// An entry has another name.
    Renamed,
    /// An entry was copied.
    Copied,
    /// An entry was moved.
    Moved,
    /// An entry was sent to the recycle bin.
    Recycled,
    /// An entry left the recycle bin.
    Restored,
    /// Everything was deleted.
    Formatted,
}

/// A change that is already saved in the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiskChange {
    /// What happened.
    pub kind: ChangeKind,
    /// The path of the entry, before the change.
    pub path: DiskPath,
    /// The path after the change, when it is another one.
    pub new_path: Option<DiskPath>,
}
