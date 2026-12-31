use jiff::Timestamp;
use uuid::Uuid;

use super::{array, checksum, file::DiskFile};
use crate::{ClusterSize, Compression, DiskHeader, Encryption, Error, Result};

pub(crate) const SIZE: usize = 64;
pub(crate) const VERSION: u16 = 1;

const MAGIC: [u8; 2] = [0x42, 0xCD];
const DESCRIPTION: &[u8] = b"File Boxer File";

impl DiskHeader {
    pub(crate) fn to_bytes(&self) -> [u8; SIZE] {
        let mut buffer = [0; SIZE];
        buffer[0..2].copy_from_slice(&MAGIC);
        buffer[2..4].copy_from_slice(&VERSION.to_be_bytes());
        buffer[4..4 + DESCRIPTION.len()].copy_from_slice(DESCRIPTION);
        buffer[20..28].copy_from_slice(&self.created_on.as_millisecond().to_be_bytes());
        buffer[28..44].copy_from_slice(self.id.as_bytes());
        buffer[44..48].copy_from_slice(&(self.cluster_size as u32).to_be_bytes());
        buffer[48] = self.encryption as u8;
        buffer[49] = self.compression as u8;
        let sum = checksum(&[&buffer[..60]]);
        buffer[60..].copy_from_slice(&sum.to_be_bytes());
        buffer
    }

    pub(crate) fn read(file: &DiskFile) -> Result<Self> {
        let not_a_disk = || Error::InvalidFormat(format!("'{}' is not a virtual disk.", file.path().display()));
        if file.len()? < SIZE as u64 {
            return Err(not_a_disk());
        }

        let mut buffer = [0; SIZE];
        file.read(0, &mut buffer)?;
        if buffer[0..2] != MAGIC || !buffer[4..].starts_with(DESCRIPTION) {
            return Err(not_a_disk());
        }

        let version = u16::from_be_bytes(array(&buffer, 2));
        if version != VERSION {
            return Err(Error::UnsupportedVersion(format!(
                "Version {version} of the virtual disk format is not supported."
            )));
        }

        let damaged = || Error::Corrupted("The header of the virtual disk is damaged.".into());
        if u32::from_be_bytes(array(&buffer, 60)) != checksum(&[&buffer[..60]]) {
            return Err(damaged());
        }

        let unsupported =
            || Error::UnsupportedVersion("The virtual disk uses options that this version does not support.".into());
        Ok(Self {
            id: Uuid::from_bytes(array(&buffer, 28)),
            created_on: Timestamp::from_millisecond(i64::from_be_bytes(array(&buffer, 20))).map_err(|_| damaged())?,
            cluster_size: ClusterSize::from_bytes(u32::from_be_bytes(array(&buffer, 44))).ok_or_else(unsupported)?,
            compression: Compression::from_byte(buffer[49]).ok_or_else(unsupported)?,
            encryption: Encryption::from_byte(buffer[48]).ok_or_else(unsupported)?,
        })
    }
}
