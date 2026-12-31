//! What is written to the disk file. See `docs/disk-format.md`.

pub(crate) mod allocator;
pub(crate) mod blob;
pub(crate) mod block;
pub(crate) mod compression;
pub(crate) mod file;
pub(crate) mod header;
pub(crate) mod security;
pub(crate) mod superblock;

/// The space before the first cluster.
pub(crate) const RESERVED_LENGTH: u64 = 4096;

/// Copies a part of a buffer whose length is known.
pub(crate) fn array<const N: usize>(buffer: &[u8], offset: usize) -> [u8; N] {
    let mut result = [0; N];
    result.copy_from_slice(&buffer[offset..offset + N]);
    result
}

/// CRC-32C without the final inversion, as the format uses it.
pub(crate) fn checksum(parts: &[&[u8]]) -> u32 {
    !parts.iter().fold(0, |crc, part| crc32c::crc32c_append(crc, part))
}
