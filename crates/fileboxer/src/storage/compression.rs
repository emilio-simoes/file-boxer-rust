use std::io;

use crate::Compression;

const ZSTANDARD_LEVEL: i32 = 5;
const BROTLI_QUALITY: i32 = 6;
const BROTLI_WINDOW: i32 = 18;

/// Compresses blocks, keeping the state that is expensive to create.
pub(crate) enum Compressor {
    None,
    Zstandard(zstd::bulk::Compressor<'static>),
    Brotli,
}

impl Compressor {
    pub fn new(compression: Compression) -> io::Result<Self> {
        Ok(match compression {
            Compression::None => Self::None,
            Compression::Zstandard => Self::Zstandard(zstd::bulk::Compressor::new(ZSTANDARD_LEVEL)?),
            Compression::Brotli => Self::Brotli,
        })
    }

    /// Compresses a block into the start of a buffer, and returns its new length. Returns nothing if it does not get smaller.
    pub fn compress(&mut self, source: &[u8], target: &mut [u8]) -> Option<usize> {
        if source.len() < 2 {
            return None;
        }

        let target = &mut target[..source.len() - 1];
        match self {
            Self::None => None,
            Self::Zstandard(compressor) => compressor.compress_to_buffer(source, target).ok(),
            Self::Brotli => {
                let parameters = brotli::enc::BrotliEncoderParams {
                    quality: BROTLI_QUALITY,
                    lgwin: BROTLI_WINDOW,
                    size_hint: source.len(),
                    ..Default::default()
                };
                let mut input = source;
                let mut output = Bounded { target, length: 0 };
                brotli::BrotliCompress(&mut input, &mut output, &parameters).ok()?;
                Some(output.length)
            }
        }
    }
}

/// Decompresses blocks.
pub(crate) enum Decompressor {
    None,
    Zstandard(zstd::bulk::Decompressor<'static>),
    Brotli,
}

impl Decompressor {
    pub fn new(compression: Compression) -> io::Result<Self> {
        Ok(match compression {
            Compression::None => Self::None,
            Compression::Zstandard => Self::Zstandard(zstd::bulk::Decompressor::new()?),
            Compression::Brotli => Self::Brotli,
        })
    }

    /// Decompresses a block that must fill the target. Returns whether it did.
    pub fn decompress(&mut self, source: &[u8], target: &mut [u8]) -> bool {
        match self {
            Self::None => false,
            Self::Zstandard(decompressor) => {
                decompressor.decompress_to_buffer(source, target).is_ok_and(|length| length == target.len())
            }
            Self::Brotli => {
                let mut input = source;
                let mut output = Bounded { target, length: 0 };
                brotli::BrotliDecompress(&mut input, &mut output).is_ok() && output.length == output.target.len()
            }
        }
    }
}

/// Writes to a buffer and fails when it is full. A slice accepts 0 bytes instead, and Brotli would try again forever.
struct Bounded<'a> {
    target: &'a mut [u8],
    length: usize,
}

impl io::Write for Bounded<'_> {
    fn write(&mut self, source: &[u8]) -> io::Result<usize> {
        let end = self.length + source.len();
        let target = self.target.get_mut(self.length..end).ok_or(io::ErrorKind::WriteZero)?;
        target.copy_from_slice(source);
        self.length = end;
        Ok(source.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compress(compression: Compression, source: &[u8]) -> Vec<u8> {
        let mut target = vec![0; source.len()];
        let length = Compressor::new(compression).unwrap().compress(source, &mut target).unwrap();
        target.truncate(length);
        target
    }

    #[test]
    fn blocks_must_have_the_expected_length() {
        let source = b"some text ".repeat(5000);
        for compression in [Compression::Brotli, Compression::Zstandard] {
            let compressed = compress(compression, &source);
            let mut decompressor = Decompressor::new(compression).unwrap();
            let mut target = vec![0; source.len()];
            assert!(decompressor.decompress(&compressed, &mut target));
            assert_eq!(target, source);
            for length in [0, 1, source.len() - 1, source.len() + 1, 2 * source.len()] {
                assert!(!decompressor.decompress(&compressed, &mut vec![0; length]), "{compression:?} {length}");
            }
            assert!(!decompressor.decompress(&compressed[..compressed.len() / 2], &mut target));
        }
    }

    #[test]
    fn blocks_that_do_not_get_smaller_are_not_compressed() {
        let source = *b"nothing repeats: 0123456789";
        for compression in [Compression::Brotli, Compression::Zstandard, Compression::None] {
            assert_eq!(Compressor::new(compression).unwrap().compress(&source, &mut [0; 27]), None);
        }
    }
}
