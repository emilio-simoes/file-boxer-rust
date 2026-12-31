use super::{array, checksum, file::DiskFile, security::KeySlot};
use crate::{Error, Result};

const SIZE: usize = 256;
const CHECKSUM_OFFSET: usize = 252;
const OFFSETS: [u64; 2] = [1024, 2048];

/// Says where the current metadata is.
#[derive(Clone, Debug, Default)]
pub(crate) struct Superblock {
    pub sequence: i64,
    pub metadata_start: i64,
    pub metadata_clusters: i64,
    pub metadata_length: i64,
    pub metadata_stored_length: i64,
    pub metadata_salt: [u8; 32],
    pub key: Option<KeySlot>,
}

impl Superblock {
    pub fn write(&self, file: &DiskFile) -> Result<()> {
        let mut buffer = [0; SIZE];
        let numbers = [
            self.sequence,
            self.metadata_start,
            self.metadata_clusters,
            self.metadata_length,
            self.metadata_stored_length,
        ];
        for (chunk, number) in buffer.as_chunks_mut().0.iter_mut().zip(numbers) {
            *chunk = number.to_be_bytes();
        }
        buffer[40..72].copy_from_slice(&self.metadata_salt);
        if let Some(key) = &self.key {
            buffer[72..76].copy_from_slice(&key.iterations.to_be_bytes());
            buffer[76..108].copy_from_slice(&key.salt);
            buffer[108..120].copy_from_slice(&key.nonce);
            buffer[120..152].copy_from_slice(&key.wrapped_key);
            buffer[152..168].copy_from_slice(&key.tag);
        }

        let sum = checksum(&[&buffer[..CHECKSUM_OFFSET]]);
        buffer[CHECKSUM_OFFSET..].copy_from_slice(&sum.to_be_bytes());
        file.write(OFFSETS[usize::from(self.sequence % 2 != 0)], &buffer)
    }

    pub fn read_current(file: &DiskFile) -> Result<Self> {
        let mut current: Option<Self> = None;
        for offset in OFFSETS {
            if let Some(candidate) = Self::try_read(file, offset)?
                && candidate.sequence > current.as_ref().map_or(0, |superblock| superblock.sequence)
            {
                current = Some(candidate);
            }
        }
        current.ok_or_else(|| Error::Corrupted("The virtual disk has no valid file system.".into()))
    }

    fn try_read(file: &DiskFile, offset: u64) -> Result<Option<Self>> {
        if file.len()? < offset + SIZE as u64 {
            return Ok(None);
        }

        let mut buffer = [0; SIZE];
        file.read(offset, &mut buffer)?;
        if u32::from_be_bytes(array(&buffer, CHECKSUM_OFFSET)) != checksum(&[&buffer[..CHECKSUM_OFFSET]]) {
            return Ok(None);
        }

        let number = |offset| i64::from_be_bytes(array(&buffer, offset));
        let iterations = u32::from_be_bytes(array(&buffer, 72));
        Ok(Some(Self {
            sequence: number(0),
            metadata_start: number(8),
            metadata_clusters: number(16),
            metadata_length: number(24),
            metadata_stored_length: number(32),
            metadata_salt: array(&buffer, 40),
            key: (iterations != 0).then(|| KeySlot {
                iterations,
                salt: array(&buffer, 76),
                nonce: array(&buffer, 108),
                wrapped_key: array(&buffer, 120),
                tag: array(&buffer, 152),
            }),
        }))
    }
}
