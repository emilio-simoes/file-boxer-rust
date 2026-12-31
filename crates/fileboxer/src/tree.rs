//! The files and directories in memory, and the rules to change them.

use std::{collections::BTreeMap, collections::HashMap, sync::Arc};

use jiff::Timestamp;
use uuid::Uuid;

use crate::{
    Attributes, DirectoryStatistics, DiskPath, Entry, EntryDetails, EntryKind, Error, Result,
    storage::{blob::Blob, security::Salt},
};

pub(crate) type Children = BTreeMap<String, Node>;

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub attributes: Attributes,
    pub owner: String,
    pub created_on: Timestamp,
    pub modified_on: Timestamp,
    pub accessed_on: Timestamp,
    pub data: NodeData,
}

#[derive(Clone, Debug)]
pub(crate) enum NodeData {
    /// A file, without a blob if it is empty.
    File(Option<Arc<Blob>>),
    Directory(Children),
}

impl Node {
    pub fn new(data: NodeData, owner: &str, now: Timestamp) -> Self {
        Self {
            attributes: Attributes::default(),
            owner: owner.into(),
            created_on: now,
            modified_on: now,
            accessed_on: now,
            data,
        }
    }

    pub fn new_directory(owner: &str, now: Timestamp) -> Self {
        Self::new(NodeData::Directory(Children::new()), owner, now)
    }

    pub fn children(&self) -> Option<&Children> {
        match &self.data {
            NodeData::Directory(children) => Some(children),
            NodeData::File(_) => None,
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Children> {
        match &mut self.data {
            NodeData::Directory(children) => Some(children),
            NodeData::File(_) => None,
        }
    }

    pub fn blob(&self) -> Option<&Arc<Blob>> {
        match &self.data {
            NodeData::File(blob) => blob.as_ref(),
            NodeData::Directory(_) => None,
        }
    }

    pub fn kind(&self) -> EntryKind {
        if self.children().is_some() { EntryKind::Directory } else { EntryKind::File }
    }

    pub fn length(&self) -> u64 {
        self.blob().map_or(0, |blob| blob.length)
    }

    pub fn find(&self, path: &DiskPath) -> Option<&Node> {
        path.segments().try_fold(self, |node, name| node.children()?.get(name))
    }

    pub fn find_mut(&mut self, path: &DiskPath) -> Option<&mut Node> {
        path.segments().try_fold(self, |node, name| node.children_mut()?.get_mut(name))
    }

    /// Calls a function with this node and everything below it, parents first.
    pub fn visit<'a>(&'a self, path: &DiskPath, function: &mut dyn FnMut(&DiskPath, &'a Node)) {
        function(path, self);
        for (name, child) in self.children().into_iter().flatten() {
            child.visit(&path.append(name), function);
        }
    }

    /// Calls a function with the blob of each file, which can be replaced.
    pub fn visit_blobs_mut(&mut self, function: &mut dyn FnMut(&mut Arc<Blob>)) {
        match &mut self.data {
            NodeData::File(Some(blob)) => function(blob),
            NodeData::File(None) => {}
            NodeData::Directory(children) => children.values_mut().for_each(|child| child.visit_blobs_mut(function)),
        }
    }

    pub fn collect_blobs(&self, blobs: &mut HashMap<Salt, Arc<Blob>>) {
        if let Some(blob) = self.blob() {
            blobs.entry(blob.salt).or_insert_with(|| blob.clone());
        }
        for child in self.children().into_iter().flatten().map(|(_, child)| child) {
            child.collect_blobs(blobs);
        }
    }

    pub fn total_length(&self) -> u64 {
        self.length() + self.children().into_iter().flatten().map(|(_, child)| child.total_length()).sum::<u64>()
    }

    /// The number of levels, which is 1 for files and empty directories.
    fn height(&self) -> usize {
        1 + self.children().into_iter().flatten().map(|(_, child)| child.height()).max().unwrap_or(0)
    }

    /// Fails if this node, or anything inside it, is read-only.
    pub fn ensure_not_read_only(&self, path: &DiskPath) -> Result<()> {
        if self.attributes.read_only {
            return Err(Error::ReadOnly(path.clone()));
        }
        self.children()
            .into_iter()
            .flatten()
            .try_for_each(|(name, child)| child.ensure_not_read_only(&path.append(name)))
    }

    /// Adds a node to this directory.
    pub fn attach(&mut self, path: &DiskPath, name: &str, node: Node, now: Timestamp) -> Result<()> {
        if path.segments().count() + node.height() > DiskPath::MAXIMUM_DEPTH {
            return Err(Error::InvalidOperation(format!(
                "Directories cannot be nested more than {} levels deep.",
                DiskPath::MAXIMUM_DEPTH
            )));
        }

        let children = self.children_mut().ok_or_else(|| Error::not_a_directory(path))?;
        if children.contains_key(name) {
            return Err(Error::AlreadyExists(path.append(name)));
        }
        children.insert(name.into(), node);
        self.modified_on = now;
        Ok(())
    }

    /// Removes a node from this directory.
    pub fn detach(&mut self, name: &str, now: Timestamp) -> Option<Node> {
        let node = self.children_mut()?.remove(name)?;
        self.modified_on = now;
        Some(node)
    }
}

/// A deleted entry that can still be restored.
#[derive(Clone, Debug)]
pub(crate) struct RecycledNode {
    pub id: Uuid,
    pub original_path: DiskPath,
    pub recycled_on: Timestamp,
    pub node: Node,
}

/// Everything about a disk that can change. It is saved with each commit.
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub label: String,
    pub owner: String,
    pub maximum_length: u64,
    pub application_data: Vec<u8>,
    pub root: Node,
    pub recycle_bin: Vec<RecycledNode>,
}

impl State {
    /// The contents in use, including the ones in the recycle bin.
    pub fn blobs(&self) -> HashMap<Salt, Arc<Blob>> {
        let mut blobs = HashMap::new();
        self.root.collect_blobs(&mut blobs);
        for item in &self.recycle_bin {
            item.node.collect_blobs(&mut blobs);
        }
        blobs
    }

    pub fn visit_blobs_mut(&mut self, function: &mut dyn FnMut(&mut Arc<Blob>)) {
        self.root.visit_blobs_mut(function);
        for item in &mut self.recycle_bin {
            item.node.visit_blobs_mut(function);
        }
    }

    pub fn get(&self, path: &DiskPath) -> Result<&Node> {
        self.root.find(path).ok_or_else(|| Error::not_found(path))
    }

    pub fn get_mut(&mut self, path: &DiskPath) -> Result<&mut Node> {
        self.root.find_mut(path).ok_or_else(|| Error::not_found(path))
    }

    pub fn directory(&self, path: &DiskPath) -> Result<&Children> {
        self.get(path)?.children().ok_or_else(|| Error::not_a_directory(path))
    }

    pub fn detach(&mut self, path: &DiskPath, now: Timestamp) -> Result<Node> {
        self.get_mut(&path.parent())?.detach(path.name(), now).ok_or_else(|| Error::not_found(path))
    }

    pub fn attach(&mut self, path: &DiskPath, node: Node, now: Timestamp) -> Result<()> {
        let parent = path.parent();
        self.get_mut(&parent)?.attach(&parent, path.name(), node, now)
    }

    /// Creates a directory and its missing parents. Returns the ones that did not exist.
    pub fn ensure_directory(&mut self, path: &DiskPath, now: Timestamp) -> Result<Vec<DiskPath>> {
        let owner = self.owner.clone();
        let mut created = Vec::new();
        let mut current = DiskPath::root();
        let mut node = &mut self.root;
        for name in path.segments() {
            let child = current.append(name);
            let exists = node.children().is_some_and(|children| children.contains_key(name));
            if !exists {
                node.attach(&current, name, Node::new_directory(&owner, now), now)?;
                created.push(child.clone());
            }
            node = match node.children_mut().and_then(|children| children.get_mut(name)) {
                Some(next) if next.children().is_some() => next,
                _ => return Err(Error::AlreadyExists(child)),
            };
            current = child;
        }
        Ok(created)
    }
}

/// What is needed to describe nodes, besides the nodes.
#[derive(Clone, Copy)]
pub(crate) struct Describer {
    pub cluster_size: u64,
    pub is_encrypted: bool,
}

impl Describer {
    pub fn entry(self, node: &Node, path: &DiskPath) -> Entry {
        let details = match &node.data {
            NodeData::File(blob) => EntryDetails::File {
                length: node.length(),
                size_on_disk: blob.as_ref().map_or(0, |blob| self.size_on_disk(blob)),
                is_compressed: blob.as_ref().is_some_and(|blob| blob.is_compressed),
                is_encrypted: self.is_encrypted,
            },
            NodeData::Directory(children) => {
                let file_count = children.values().filter(|child| child.kind() == EntryKind::File).count();
                EntryDetails::Directory { file_count, directory_count: children.len() - file_count }
            }
        };
        Entry {
            path: path.clone(),
            attributes: node.attributes,
            owner: node.owner.clone(),
            created_on: node.created_on,
            modified_on: node.modified_on,
            accessed_on: node.accessed_on,
            details,
        }
    }

    pub fn statistics(self, directory: &Children, recursive: bool, include_hidden: bool) -> DirectoryStatistics {
        let mut result = DirectoryStatistics::default();
        let mut blobs = HashMap::new();
        let mut pending = vec![directory];
        while let Some(children) = pending.pop() {
            for child in children.values().filter(|child| include_hidden || !child.attributes.hidden) {
                if let Some(grandchildren) = child.children() {
                    result.directories += 1;
                    if recursive {
                        pending.push(grandchildren);
                    }
                } else {
                    result.files += 1;
                    result.length += child.length();
                    child.collect_blobs(&mut blobs);
                }
            }
        }
        result.size_on_disk = blobs.values().map(|blob| self.size_on_disk(blob)).sum();
        result
    }

    fn size_on_disk(self, blob: &Blob) -> u64 {
        blob.cluster_count() * self.cluster_size
    }
}
