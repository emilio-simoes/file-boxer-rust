use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::Arc,
};

use zeroize::Zeroizing;

use super::{
    RESERVED_LENGTH,
    allocator::{ClusterAllocator, Extent},
    array,
    block::{BLOCK_SIZE, BlockDecoder, BlockEncoder, Format, HEADER_SIZE, payload_length},
    file::DiskFile,
    security::{Salt, random},
};
use crate::{Error, Result};

/// A sequence of bytes stored in clusters. It never changes, and its salt identifies it.
#[derive(Debug)]
pub(crate) struct Blob {
    pub salt: Salt,
    pub length: u64,
    pub stored_length: u64,
    pub is_compressed: bool,
    pub extents: Vec<Extent>,
}

impl Blob {
    pub fn cluster_count(&self) -> u64 {
        self.extents.iter().map(|extent| extent.count).sum()
    }
}

/// Reads and writes blobs in a disk file.
#[derive(Clone)]
pub(crate) struct BlobStore {
    pub file: Arc<DiskFile>,
    pub format: Arc<Format>,
    pub cluster_size: u64,
}

impl BlobStore {
    pub fn offset(&self, cluster: u64) -> u64 {
        cluster.saturating_mul(self.cluster_size).saturating_add(RESERVED_LENGTH)
    }

    /// Stores everything left in a reader. Returns nothing if it is empty.
    pub fn write(
        &self,
        source: &mut dyn Read,
        allocator: &mut ClusterAllocator,
        maximum_length: u64,
        on_block: &mut dyn FnMut(usize) -> Result<()>,
    ) -> Result<Option<Blob>> {
        let mut writer = ClusterWriter::new(self, allocator, maximum_length);
        let result = self.write_blocks(source, &mut writer, on_block);
        if !matches!(result, Ok(Some(_))) {
            let extents = std::mem::take(&mut writer.extents);
            writer.allocator.release(&extents);
        }
        result
    }

    fn write_blocks(
        &self,
        source: &mut dyn Read,
        writer: &mut ClusterWriter<'_>,
        on_block: &mut dyn FnMut(usize) -> Result<()>,
    ) -> Result<Option<Blob>> {
        // The buffers have the contents of files, so they are erased at the end.
        let mut current = Zeroizing::new(vec![0; BLOCK_SIZE]);
        let mut next = Zeroizing::new(vec![0; BLOCK_SIZE]);
        let mut count = fill(source, &mut current)?;
        if count == 0 {
            return Ok(None);
        }

        let salt = random()?;
        let mut encoder = BlockEncoder::new(&self.format, &salt)?;
        let (mut length, mut stored_length) = (0, 0);
        while count > 0 {
            on_block(0)?;
            let next_count = if count == BLOCK_SIZE { fill(source, &mut next)? } else { 0 };
            let encoded = encoder.encode(&current[..count], next_count == 0)?;
            writer.write(encoded)?;
            length += count as u64;
            stored_length += encoded.len() as u64;
            on_block(count)?;
            std::mem::swap(&mut current, &mut next);
            count = next_count;
        }

        writer.complete()?;
        let extents = writer.extents.clone();
        Ok(Some(Blob { salt, length, stored_length, is_compressed: encoder.is_compressed, extents }))
    }

    /// Stores the metadata, always in one piece and without looking at the maximum length.
    pub fn write_contiguous(&self, source: &[u8], allocator: &mut ClusterAllocator) -> Result<Blob> {
        let salt = random()?;
        let mut encoder = BlockEncoder::new(&self.format, &salt)?;
        let mut stored = Vec::new();
        let last = source.len().div_ceil(BLOCK_SIZE) - 1;
        for (index, block) in source.chunks(BLOCK_SIZE).enumerate() {
            stored.extend_from_slice(encoder.encode(block, index == last)?);
        }

        let stored_length = stored.len() as u64;
        let extent = allocator.allocate_contiguous(stored_length.div_ceil(self.cluster_size));
        stored.resize(to_usize(extent.count * self.cluster_size), 0);
        self.file.write(self.offset(extent.start), &stored)?;
        Ok(Blob {
            salt,
            length: source.len() as u64,
            stored_length,
            is_compressed: encoder.is_compressed,
            extents: vec![extent],
        })
    }

    /// Copies a blob to another file in one piece and in its stored form, without decrypting it.
    pub fn copy_to(
        &self,
        blob: &Blob,
        target: &DiskFile,
        allocator: &mut ClusterAllocator,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<Extent> {
        let extent = allocator.allocate_contiguous(blob.cluster_count());
        let mut position = self.offset(extent.start);
        let mut buffer = vec![0; ClusterWriter::BUFFER_SIZE];
        for source in &blob.extents {
            let mut offset = self.offset(source.start);
            let mut remaining = source.count * self.cluster_size;
            while remaining > 0 {
                check()?;
                let count = remaining.min(buffer.len() as u64);
                let part = &mut buffer[..to_usize(count)];
                self.file.read(offset, part)?;
                target.write(position, part)?;
                offset += count;
                position += count;
                remaining -= count;
            }
        }
        Ok(extent)
    }
}

/// Only for numbers that are known to be small, such as the size of a buffer.
fn to_usize(value: u64) -> usize {
    usize::try_from(value).expect("the value fits in memory")
}

/// Reads until the buffer is full or there is nothing left.
fn fill(source: &mut dyn Read, buffer: &mut [u8]) -> Result<usize> {
    let mut count = 0;
    while count < buffer.len() {
        match source.read(&mut buffer[count..]) {
            Ok(0) => break,
            Ok(read) => count += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(count)
}

/// Writes a stream of bytes to free clusters, in large pieces.
struct ClusterWriter<'a> {
    store: &'a BlobStore,
    allocator: &'a mut ClusterAllocator,
    limit: u64,
    maximum_length: u64,
    buffer: Vec<u8>,
    extents: Vec<Extent>,
}

impl<'a> ClusterWriter<'a> {
    /// A multiple of every cluster size.
    const BUFFER_SIZE: usize = 1024 * 1024;

    fn new(store: &'a BlobStore, allocator: &'a mut ClusterAllocator, maximum_length: u64) -> Self {
        let limit = maximum_length.saturating_sub(RESERVED_LENGTH) / store.cluster_size;
        Self { store, allocator, limit, maximum_length, buffer: Vec::with_capacity(BLOCK_SIZE), extents: Vec::new() }
    }

    fn write(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let count = data.len().min(Self::BUFFER_SIZE - self.buffer.len());
            self.buffer.extend_from_slice(&data[..count]);
            data = &data[count..];
            if self.buffer.len() == Self::BUFFER_SIZE {
                self.flush()?;
            }
        }
        Ok(())
    }

    /// Fills the last cluster with zeros and writes it.
    fn complete(&mut self) -> Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let length = (self.buffer.len() as u64).next_multiple_of(self.store.cluster_size);
        self.buffer.resize(to_usize(length), 0);
        self.flush()
    }

    fn flush(&mut self) -> Result<()> {
        let count = self.buffer.len() as u64 / self.store.cluster_size;
        let previous_end = self.extents.last().map(|extent| extent.end());
        let extents = self
            .allocator
            .allocate(count, self.limit, previous_end)
            .ok_or(Error::DiskFull { maximum_length: self.maximum_length })?;
        // They are noted before writing, so they are released if writing fails.
        for extent in &extents {
            match self.extents.last_mut() {
                Some(last) if last.end() == extent.start => last.count += extent.count,
                _ => self.extents.push(*extent),
            }
        }

        let mut data = self.buffer.as_slice();
        for extent in extents {
            let (part, rest) = data.split_at(to_usize(extent.count * self.store.cluster_size));
            self.store.file.write(self.store.offset(extent.start), part)?;
            data = rest;
        }
        self.buffer.clear();
        Ok(())
    }
}

/// Reads a blob from any position.
pub(crate) struct BlobReader {
    store: BlobStore,
    blob: Arc<Blob>,
    decoder: BlockDecoder,
    /// Where each range ends, in the stored bytes.
    extent_ends: Vec<u64>,
    /// The stored position of each block found so far. It depends on how well the previous blocks were compressed.
    block_offsets: Vec<u64>,
    block: Zeroizing<Vec<u8>>,
    body: Zeroizing<Vec<u8>>,
    current: Option<u64>,
    position: u64,
}

impl BlobReader {
    pub fn new(store: BlobStore, blob: Arc<Blob>) -> Result<Self> {
        let mut end = 0u64;
        let extent_ends = blob
            .extents
            .iter()
            .map(|extent| {
                end = end.saturating_add(extent.count.saturating_mul(store.cluster_size));
                end
            })
            .collect();
        Ok(Self {
            decoder: BlockDecoder::new(&store.format, &blob.salt)?,
            store,
            blob,
            extent_ends,
            block_offsets: vec![0],
            block: Zeroizing::new(vec![0; BLOCK_SIZE]),
            body: Zeroizing::new(Vec::new()),
            current: None,
            position: 0,
        })
    }

    pub fn len(&self) -> u64 {
        self.blob.length
    }

    fn block_length(&self, block: u64) -> usize {
        to_usize((self.len() - block * BLOCK_SIZE as u64).min(BLOCK_SIZE as u64))
    }

    fn load(&mut self, block: u64) -> Result<()> {
        if self.current == Some(block) {
            return Ok(());
        }

        self.current = None;
        let index = usize::try_from(block).map_err(|_| Error::damaged_contents())?;
        while self.block_offsets.len() <= index {
            let offset = self.block_offsets[self.block_offsets.len() - 1];
            let length = payload_length(self.read_header(offset)?)?;
            self.block_offsets.push(offset + (HEADER_SIZE + length + self.decoder.tag_size()) as u64);
        }

        let offset = self.block_offsets[index];
        let header = self.read_header(offset)?;
        let mut body = std::mem::take(&mut self.body);
        body.resize(payload_length(header)? + self.decoder.tag_size(), 0);
        let result = self.read_stored(offset + HEADER_SIZE as u64, &mut body);
        self.body = body;
        result?;

        let length = self.block_length(block);
        let is_final = block == (self.len() - 1) / BLOCK_SIZE as u64;
        self.decoder.decode(block, is_final, header, &mut self.body, &mut self.block[..length])?;
        self.current = Some(block);
        Ok(())
    }

    fn read_header(&self, offset: u64) -> Result<[u8; HEADER_SIZE]> {
        let mut header = [0; HEADER_SIZE];
        self.read_stored(offset, &mut header)?;
        Ok(array(&header, 0))
    }

    fn read_stored(&self, mut offset: u64, mut buffer: &mut [u8]) -> Result<()> {
        if offset + buffer.len() as u64 > self.blob.stored_length {
            return Err(Error::damaged_contents());
        }

        while !buffer.is_empty() {
            let index = self.extent_ends.partition_point(|end| *end <= offset);
            let extent = self.blob.extents.get(index).ok_or_else(Error::damaged_contents)?;
            let start = if index == 0 { 0 } else { self.extent_ends[index - 1] };
            let count = to_usize((self.extent_ends[index] - offset).min(buffer.len() as u64));
            let (part, rest) = buffer.split_at_mut(count);
            self.store.file.read(self.store.offset(extent.start).saturating_add(offset - start), part)?;
            buffer = rest;
            offset += count as u64;
        }
        Ok(())
    }
}

impl Read for BlobReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() || self.position >= self.len() {
            return Ok(0);
        }

        let block = self.position / BLOCK_SIZE as u64;
        self.load(block)?;
        let start = to_usize(self.position % BLOCK_SIZE as u64);
        let count = buffer.len().min(self.block_length(block) - start);
        buffer[..count].copy_from_slice(&self.block[start..start + count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for BlobReader {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let position = match target {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.len().checked_add_signed(offset),
        };
        self.position = position
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Cannot seek before the start of the file."))?;
        Ok(self.position)
    }
}
