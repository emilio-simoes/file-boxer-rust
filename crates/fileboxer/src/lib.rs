#![doc = include_str!("../README.md")]
#![warn(missing_docs, missing_debug_implementations)]

/// The version of this library.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

mod dates;
mod disk;
mod error;
mod files;
mod maintenance;
mod metadata;
mod monitor;
mod path;
mod recycle_bin;
mod search;
mod session;
mod size;
mod storage;
mod text;
mod transfer;
mod tree;
mod types;

pub use dates::Clock;
pub use disk::{DiskOptions, Subscription, Transaction, VirtualDisk};
pub use error::{Error, Result};
pub use files::{FileReader, Files};
pub use maintenance::{BACKUP_EXTENSION, Maintenance, Verification, back_up, restore_backup};
pub use monitor::{CancellationToken, Monitor, Progress};
pub use path::{DiskPath, IntoDiskPath};
pub use recycle_bin::RecycleBin;
pub use search::{AttributesFilter, DateField, DateFilter, EntryFilter, Finder, PatternType, SearchQuery, SizeFilter};
pub use size::{format_size, format_size_with, parse_size};
pub use transfer::{Transfer, TransferOptions};
pub use types::{
    Attributes, ChangeKind, ClusterSize, Compression, DirectoryStatistics, DiskChange, DiskHeader, DiskInfo,
    Encryption, Entry, EntryDetails, EntryKind, RecycledEntry,
};

/// The crate that the dates of this one use.
pub use jiff;
/// The crate that the identifiers of this one use.
pub use uuid;
