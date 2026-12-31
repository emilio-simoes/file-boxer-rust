//! Converts the state of a disk to and from its stored form, described in `docs/disk-format.md`.

use std::{collections::HashMap, sync::Arc};

use jiff::Timestamp;
use uuid::Uuid;

use crate::{
    Attributes, DiskPath, Error, Result, dates,
    storage::{
        allocator::Extent,
        blob::Blob,
        security::{SALT_SIZE, Salt},
    },
    tree::{Children, Node, NodeData, RecycledNode, State},
};

const VERSION: u8 = 1;
const FILE: u8 = 0;
const DIRECTORY: u8 = 1;
pub(crate) const MAXIMUM_APPLICATION_DATA_LENGTH: usize = 4096;

pub(crate) fn write(state: &State) -> Vec<u8> {
    let mut writer = Writer { output: vec![VERSION], numbers: HashMap::new() };
    writer.text(&state.label);
    writer.text(&state.owner);
    writer.number(i64::try_from(state.maximum_length).unwrap_or(i64::MAX));
    writer.count(state.application_data.len() as u64);
    writer.output.extend_from_slice(&state.application_data);

    let blobs = state.blobs();
    writer.count(blobs.len() as u64);
    for (index, blob) in blobs.values().enumerate() {
        writer.blob(blob);
        writer.numbers.insert(blob.salt, index as u64 + 1);
    }

    writer.node("", &state.root);
    writer.count(state.recycle_bin.len() as u64);
    for item in &state.recycle_bin {
        writer.output.extend_from_slice(item.id.as_bytes());
        writer.text(item.original_path.as_str());
        writer.date(item.recycled_on);
        writer.node(item.original_path.name(), &item.node);
    }
    writer.output
}

struct Writer {
    output: Vec<u8>,
    /// The number of each blob.
    numbers: HashMap<Salt, u64>,
}

impl Writer {
    fn count(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.output.push(value.to_le_bytes()[0] | 0x80);
            value >>= 7;
        }
        self.output.push(value.to_le_bytes()[0]);
    }

    fn number(&mut self, value: i64) {
        self.output.extend_from_slice(&value.to_le_bytes());
    }

    fn date(&mut self, value: Timestamp) {
        self.number(dates::to_ticks(value));
    }

    fn text(&mut self, value: &str) {
        self.count(value.len() as u64);
        self.output.extend_from_slice(value.as_bytes());
    }

    fn blob(&mut self, blob: &Blob) {
        self.output.extend_from_slice(&blob.salt);
        self.count(blob.length);
        self.count(blob.stored_length);
        self.output.push(blob.is_compressed.into());
        self.count(blob.extents.len() as u64);
        for extent in &blob.extents {
            self.count(extent.start);
            self.count(extent.count);
        }
    }

    fn node(&mut self, name: &str, node: &Node) {
        self.output.push(if node.children().is_some() { DIRECTORY } else { FILE });
        self.text(name);
        self.output.push(node.attributes.to_byte());
        self.text(&node.owner);
        self.date(node.created_on);
        self.date(node.modified_on);
        self.date(node.accessed_on);
        match &node.data {
            NodeData::File(blob) => {
                let number = blob.as_ref().map_or(0, |blob| self.numbers[&blob.salt]);
                self.count(number);
            }
            NodeData::Directory(children) => {
                self.count(children.len() as u64);
                for (name, child) in children {
                    self.node(name, child);
                }
            }
        }
    }
}

/// Reads the state. The data is not trusted, so everything is checked.
pub(crate) fn read(data: &[u8]) -> Result<State> {
    let version = data.first().ok_or_else(Error::damaged_file_system)?;
    if *version != VERSION {
        return Err(Error::UnsupportedVersion(format!("Version {version} of the file system is not supported.")));
    }
    Reader { data: &data[1..], blobs: Vec::new() }.state().ok_or_else(Error::damaged_file_system)
}

/// Every method returns nothing if the data is not valid.
struct Reader<'a> {
    data: &'a [u8],
    blobs: Vec<Arc<Blob>>,
}

impl Reader<'_> {
    fn state(&mut self) -> Option<State> {
        let label = self.text()?;
        let owner = self.text()?;
        let maximum_length = u64::try_from(self.number()?).unwrap_or(0);
        let length = self.count()?;
        if length > MAXIMUM_APPLICATION_DATA_LENGTH {
            return None;
        }
        let application_data = self.take(length)?.to_vec();

        for _ in 0..self.count()? {
            let blob = self.blob()?;
            self.blobs.push(Arc::new(blob));
        }

        let (_, root) = self.node(0)?;
        root.children()?;
        let mut recycle_bin = Vec::new();
        for _ in 0..self.count()? {
            let id = Uuid::from_slice(self.take(16)?).ok()?;
            let original_path = DiskPath::parse(&self.text()?).ok()?;
            let recycled_on = self.date()?;
            let (_, node) = self.node(1)?;
            recycle_bin.push(RecycledNode { id, original_path, recycled_on, node });
        }
        Some(State { label, owner, maximum_length, application_data, root, recycle_bin })
    }

    fn take(&mut self, length: usize) -> Option<&[u8]> {
        let (taken, rest) = self.data.split_at_checked(length)?;
        self.data = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn number(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn date(&mut self) -> Option<Timestamp> {
        dates::from_ticks(self.number()?)
    }

    /// Reads a count that must fit in a signed number, like in the other implementations.
    fn long_count(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..63).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn count(&mut self) -> Option<usize> {
        i32::try_from(self.long_count()?).ok().and_then(|count| usize::try_from(count).ok())
    }

    fn text(&mut self) -> Option<String> {
        let length = self.count()?;
        Some(std::str::from_utf8(self.take(length)?).ok()?.to_owned())
    }

    fn blob(&mut self) -> Option<Blob> {
        let salt: Salt = self.take(SALT_SIZE)?.try_into().ok()?;
        let length = self.long_count()?;
        let stored_length = self.long_count()?;
        let is_compressed = self.byte()? != 0;
        let mut extents = Vec::new();
        for _ in 0..self.count()? {
            let extent = Extent { start: self.long_count()?, count: self.long_count()? };
            let is_valid = extent.count > 0 && extent.start.checked_add(extent.count)? <= i64::MAX.cast_unsigned();
            is_valid.then(|| extents.push(extent))?;
        }
        (length > 0 && stored_length > 0).then_some(Blob { salt, length, stored_length, is_compressed, extents })
    }

    fn node(&mut self, depth: usize) -> Option<(String, Node)> {
        if depth > DiskPath::MAXIMUM_DEPTH {
            return None;
        }

        let marker = self.byte()?;
        let mut name = self.text()?;
        if depth > 0 {
            // Names are checked because they become the names of files in the computer when they are exported.
            name = DiskPath::normalize_name(&name).ok()?;
        }
        let attributes = Attributes::from_byte(self.byte()?);
        let owner = self.text()?;
        let (created_on, modified_on, accessed_on) = (self.date()?, self.date()?, self.date()?);
        let data = match marker {
            FILE => NodeData::File(match self.count()? {
                0 => None,
                number => Some(self.blobs.get(number - 1)?.clone()),
            }),
            DIRECTORY => {
                let mut children = Children::new();
                for _ in 0..self.count()? {
                    let (name, child) = self.node(depth + 1)?;
                    if children.insert(name, child).is_some() {
                        return None;
                    }
                }
                NodeData::Directory(children)
            }
            _ => return None,
        };
        Some((name, Node { attributes, owner, created_on, modified_on, accessed_on, data }))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use jiff::Timestamp;

    use super::*;
    use crate::{
        DiskPath,
        storage::{allocator::Extent, blob::Blob},
        tree::{Node, NodeData, RecycledNode, State},
    };

    fn state() -> State {
        let now = Timestamp::UNIX_EPOCH;
        let path = |path| DiskPath::parse(path).unwrap();
        let file = |blob| Node::new(NodeData::File(blob), "me", now);
        let blob = Blob {
            salt: [7; 32],
            length: 10,
            stored_length: 20,
            is_compressed: false,
            extents: vec![Extent { start: 3, count: 1 }],
        };
        let mut state = State {
            label: "label".into(),
            owner: "me".into(),
            maximum_length: 1_000_000,
            application_data: vec![1, 2, 3],
            root: Node::new_directory("me", now),
            recycle_bin: Vec::new(),
        };
        state.ensure_directory(&path("/directory"), now).unwrap();
        state.attach(&path("/file"), file(Some(Arc::new(blob))), now).unwrap();
        state.attach(&path("/directory/empty"), file(None), now).unwrap();
        state.recycle_bin.push(RecycledNode {
            id: uuid::Uuid::from_bytes([9; 16]),
            original_path: path("/old"),
            recycled_on: now,
            node: file(None),
        });
        state
    }

    #[test]
    fn the_metadata_survives() {
        let data = write(&state());
        let read = read(&data).unwrap();
        assert_eq!(write(&read), data);
        assert_eq!(read.label, "label");
        assert!(read.root.find(&DiskPath::parse("/directory/empty").unwrap()).is_some());
    }

    #[test]
    fn invalid_metadata_with_a_valid_checksum_is_rejected() {
        let original = write(&state());
        let mut seed = 11u64;
        let mut random = |limit: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % limit
        };
        let mut accepted = 0;
        for _ in 0..50_000 {
            let mut changed = original.clone();
            for _ in 0..=random(3) {
                let position = random(changed.len());
                changed[position] = random(256) as u8;
            }
            match read(&changed) {
                Ok(_) => accepted += 1,
                Err(Error::Corrupted(_) | Error::UnsupportedVersion(_)) => {}
                Err(error) => panic!("{error:?}"),
            }
        }
        assert!((100..49_900).contains(&accepted), "{accepted}");
    }
}
