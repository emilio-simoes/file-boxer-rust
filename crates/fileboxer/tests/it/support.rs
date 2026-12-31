use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use fileboxer::{
    Clock, Compression, DiskOptions, Encryption, Entry, Error, Monitor, Result, VirtualDisk,
    jiff::{SignedDuration, Timestamp},
};
use tempfile::TempDir;

pub const PASSWORD: &str = "pássword 🔑";

/// Fails unless a result is a certain error.
#[macro_export]
macro_rules! assert_error {
    ($result:expr, $pattern:pat $(if $guard:expr)?) => {
        match $result {
            Err($pattern) $(if $guard)? => {}
            other => panic!("expected {}, not {other:?}", stringify!($pattern)),
        }
    };
}

/// A folder for the files of a test, and a clock that only moves when asked.
pub struct Fixture {
    pub folder: TempDir,
    clock: Arc<Mutex<Timestamp>>,
}

impl Fixture {
    pub fn new() -> Self {
        // The creation date of a disk has milliseconds, and the other dates have ticks of 100 ns.
        let now = "2024-05-06T07:08:09.123Z".parse().unwrap();
        Self { folder: tempfile::tempdir().unwrap(), clock: Arc::new(Mutex::new(now)) }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn disk_file(&self) -> PathBuf {
        self.path("test.fbox")
    }

    pub fn now(&self) -> Timestamp {
        *self.clock.lock().unwrap()
    }

    pub fn advance(&self, seconds: i64) {
        *self.clock.lock().unwrap() += SignedDuration::from_secs(seconds);
    }

    fn clock(&self) -> Clock {
        let clock = self.clock.clone();
        Arc::new(move || *clock.lock().unwrap())
    }

    pub fn options(&self, encryption: Encryption, compression: Compression) -> DiskOptions {
        DiskOptions {
            owner: "me".into(),
            encryption,
            compression,
            password: (encryption != Encryption::None).then(|| PASSWORD.into()),
            key_derivation_iterations: 210_000,
            clock: self.clock(),
            ..DiskOptions::default()
        }
    }

    pub fn plain(&self) -> DiskOptions {
        self.options(Encryption::None, Compression::None)
    }

    pub fn create(&self) -> VirtualDisk {
        self.create_with(&self.plain()).unwrap()
    }

    pub fn create_with(&self, options: &DiskOptions) -> Result<VirtualDisk> {
        VirtualDisk::create(self.disk_file(), options)
    }

    pub fn open(&self) -> VirtualDisk {
        self.try_open(Some(PASSWORD)).unwrap()
    }

    /// Opens the disk with a password, which is only used if it is encrypted.
    pub fn try_open(&self, password: Option<&str>) -> Result<VirtualDisk> {
        let is_encrypted = VirtualDisk::read_header(self.disk_file()).is_ok_and(|header| header.is_encrypted());
        VirtualDisk::open_with(self.disk_file(), password.filter(|_| is_encrypted), false, self.clock())
    }

    pub fn host_file(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub fn file_count(&self) -> usize {
        fs::read_dir(self.folder.path()).unwrap().count()
    }
}

/// A sequence that looks random but is always the same for a seed.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x2545_F491_4F6C_DD1D)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        ((self.next() >> 11) % limit as u64) as usize
    }
}

pub fn random_bytes(length: usize, seed: u64) -> Vec<u8> {
    let mut random = Random::new(seed);
    let mut bytes = Vec::with_capacity(length + 8);
    while bytes.len() < length {
        bytes.extend_from_slice(&random.next().to_le_bytes());
    }
    bytes.truncate(length);
    bytes
}

pub fn paths(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.path.as_str()).collect()
}

pub fn assert_healthy(disk: &VirtualDisk) {
    let result = disk.maintenance().verify(&mut Monitor::new()).unwrap();
    assert!(result.is_healthy(), "{result:?}");
}

pub fn read(path: impl AsRef<Path>) -> Vec<u8> {
    fs::read(path).unwrap()
}

pub fn is_library_error(error: &Error) -> bool {
    matches!(
        error,
        Error::Corrupted(_) | Error::InvalidFormat(_) | Error::UnsupportedVersion(_) | Error::InvalidPassword { .. }
    )
}
