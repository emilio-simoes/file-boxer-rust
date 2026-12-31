use super::{
    compression::{Compressor, Decompressor},
    security::{Key, Protector, Salt},
};
use crate::{Compression, Encryption, Error, Result};

pub(crate) const BLOCK_SIZE: usize = 128 * 1024;
pub(crate) const HEADER_SIZE: usize = 4;

const COMPRESSED: u32 = 0x8000_0000;
const FINAL: u32 = 0x4000_0000;
const LENGTH_MASK: u32 = 0x3FFF_FFFF;

/// How the blocks of a disk are compressed and protected.
pub(crate) struct Format {
    pub compression: Compression,
    pub encryption: Encryption,
    pub master_key: Option<Key>,
}

impl Format {
    pub fn protector(&self, salt: &Salt) -> Result<Protector> {
        Protector::new(self.encryption, self.master_key.as_ref(), salt)
    }
}

/// Converts the blocks of a blob to their stored form.
pub(crate) struct BlockEncoder {
    compressor: Compressor,
    protector: Protector,
    encoded: Vec<u8>,
    index: u64,
    pub is_compressed: bool,
}

impl BlockEncoder {
    pub fn new(format: &Format, salt: &Salt) -> Result<Self> {
        Ok(Self {
            compressor: Compressor::new(format.compression)?,
            protector: format.protector(salt)?,
            encoded: vec![0; HEADER_SIZE + BLOCK_SIZE + 16],
            index: 0,
            is_compressed: false,
        })
    }

    /// Returns the stored form of the next block. The last one is marked, so a truncated blob is always noticed.
    pub fn encode(&mut self, source: &[u8], is_final: bool) -> Result<&[u8]> {
        let compressed = self.compressor.compress(source, &mut self.encoded[HEADER_SIZE..]);
        let length = compressed.unwrap_or(source.len());
        if compressed.is_none() {
            self.encoded[HEADER_SIZE..HEADER_SIZE + length].copy_from_slice(source);
        }

        let flags = if compressed.is_some() { COMPRESSED } else { 0 } | if is_final { FINAL } else { 0 };
        let header = (u32::try_from(length).expect("blocks are small") | flags).to_be_bytes();
        let end = HEADER_SIZE + length + self.protector.tag_size();
        let (payload, tag) = self.encoded[HEADER_SIZE..end].split_at_mut(length);
        self.protector.protect(self.index, &header, payload, tag)?;
        self.encoded[..HEADER_SIZE].copy_from_slice(&header);
        self.index += 1;
        self.is_compressed |= compressed.is_some();
        Ok(&self.encoded[..end])
    }
}

/// Reads the length of the payload from the header of a block.
pub(crate) fn payload_length(header: [u8; HEADER_SIZE]) -> Result<usize> {
    let length = (u32::from_be_bytes(header) & LENGTH_MASK) as usize;
    if (1..=BLOCK_SIZE).contains(&length) { Ok(length) } else { Err(Error::damaged_contents()) }
}

/// Converts stored blocks to the original contents.
pub(crate) struct BlockDecoder {
    decompressor: Decompressor,
    protector: Protector,
}

impl BlockDecoder {
    pub fn new(format: &Format, salt: &Salt) -> Result<Self> {
        Ok(Self { decompressor: Decompressor::new(format.compression)?, protector: format.protector(salt)? })
    }

    pub fn tag_size(&self) -> usize {
        self.protector.tag_size()
    }

    /// Checks a block and writes its contents to the target. The body is the payload and the tag, and does not keep its value.
    pub fn decode(
        &mut self,
        index: u64,
        is_final: bool,
        header: [u8; HEADER_SIZE],
        body: &mut [u8],
        target: &mut [u8],
    ) -> Result<()> {
        let flags = u32::from_be_bytes(header);
        let is_compressed = flags & COMPRESSED != 0;
        let (payload, tag) = body.split_at_mut(body.len() - self.tag_size());
        if (flags & FINAL != 0) != is_final
            || (!is_compressed && payload.len() != target.len())
            || !self.protector.unprotect(index, &header, payload, tag)
        {
            return Err(Error::damaged_contents());
        }

        if !is_compressed {
            target.copy_from_slice(payload);
        } else if !self.decompressor.decompress(payload, target) {
            return Err(Error::damaged_contents());
        }
        Ok(())
    }
}
