use crate::{Error, Result};

/// A range of clusters that follow each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Extent {
    pub start: u64,
    pub count: u64,
}

impl Extent {
    pub fn end(self) -> u64 {
        self.start + self.count
    }
}

/// Knows which clusters are free.
#[derive(Debug, Default)]
pub(crate) struct ClusterAllocator {
    /// Sorted by start, never overlapping or adjacent.
    free: Vec<Extent>,
    /// Clusters that the saved state still uses. They are only free after the next commit.
    pending: Vec<Extent>,
    end: u64,
}

impl ClusterAllocator {
    pub fn new(used: impl IntoIterator<Item = Extent>) -> Result<Self> {
        let mut used: Vec<_> = used.into_iter().collect();
        used.sort_unstable_by_key(|extent| extent.start);
        let mut result = Self::default();
        for extent in used {
            if extent.start < result.end || extent.count == 0 {
                return Err(Error::Corrupted("Two files use the same space in the virtual disk.".into()));
            }
            if extent.start > result.end {
                result.free.push(Extent { start: result.end, count: extent.start - result.end });
            }
            result.end = extent.end();
        }
        Ok(result)
    }

    /// The first cluster after the ones in use.
    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn used(&self) -> u64 {
        self.end - self.free.iter().chain(&self.pending).map(|extent| extent.count).sum::<u64>()
    }

    /// Finds free clusters before a limit, in as few pieces as possible. Returns nothing if there are not enough.
    pub fn allocate(&mut self, count: u64, limit: u64, previous_end: Option<u64>) -> Option<Vec<Extent>> {
        debug_assert!(count > 0);
        if let Some(extent) = previous_end.and_then(|start| self.try_continue(start, count, limit)) {
            return Some(vec![extent]);
        }

        let best = (0..self.free.len())
            .filter(|&index| self.free[index].count >= count && self.free[index].end() <= limit)
            .min_by_key(|&index| self.free[index].count);
        if let Some(index) = best {
            return Some(vec![self.take_from(index, count)]);
        }

        if self.end.checked_add(count)? <= limit {
            Some(vec![self.extend(count)])
        } else {
            self.allocate_fragments(count, limit)
        }
    }

    /// Finds free clusters in a single piece, without any limit.
    pub fn allocate_contiguous(&mut self, count: u64) -> Extent {
        let extents = self.allocate(count, u64::MAX, None);
        extents.and_then(|extents| extents.first().copied()).expect("there is no limit to reach")
    }

    /// Notes clusters that will be free after the next commit.
    pub fn release(&mut self, extents: &[Extent]) {
        self.pending.extend_from_slice(extents);
    }

    /// Frees the released clusters, and forgets the ones at the end.
    pub fn complete_commit(&mut self) {
        if !self.pending.is_empty() {
            let mut all = std::mem::take(&mut self.free);
            all.append(&mut self.pending);
            all.sort_unstable_by_key(|extent| extent.start);
            for extent in all {
                match self.free.last_mut() {
                    Some(last) if last.end() == extent.start => last.count += extent.count,
                    _ => self.free.push(extent),
                }
            }
        }

        if let Some(last) = self.free.pop_if(|last| last.end() == self.end) {
            self.end = last.start;
        }
    }

    fn try_continue(&mut self, start: u64, count: u64, limit: u64) -> Option<Extent> {
        if start == self.end {
            return (self.end.checked_add(count)? <= limit).then(|| self.extend(count));
        }
        let index = self.free.iter().position(|extent| extent.start == start && extent.count >= count)?;
        Some(self.take_from(index, count))
    }

    fn allocate_fragments(&mut self, mut count: u64, limit: u64) -> Option<Vec<Extent>> {
        let mut available: Vec<_> = self.free.iter().copied().filter(|extent| extent.end() <= limit).collect();
        let room = limit.saturating_sub(self.end);
        if available.iter().map(|extent| extent.count).sum::<u64>() + room < count {
            return None;
        }

        available.sort_by_key(|extent| std::cmp::Reverse(extent.count));
        let mut result = Vec::new();
        for extent in available {
            if count == 0 {
                break;
            }
            let taken = count.min(extent.count);
            if let Some(index) = self.free.iter().position(|free| *free == extent) {
                result.push(self.take_from(index, taken));
                count -= taken;
            }
        }
        if count > 0 {
            result.push(self.extend(count));
        }
        Some(result)
    }

    fn take_from(&mut self, index: usize, count: u64) -> Extent {
        let extent = &mut self.free[index];
        let start = extent.start;
        if extent.count == count {
            self.free.remove(index);
        } else {
            extent.start += count;
            extent.count -= count;
        }
        Extent { start, count }
    }

    fn extend(&mut self, count: u64) -> Extent {
        let extent = Extent { start: self.end, count };
        self.end += count;
        extent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extent(start: u64, count: u64) -> Extent {
        Extent { start, count }
    }

    #[test]
    fn the_smallest_space_that_fits_is_used() {
        let mut allocator = ClusterAllocator::new([extent(5, 1), extent(8, 1)]).unwrap();
        assert_eq!(allocator.allocate(2, 100, None).unwrap(), [extent(6, 2)]);
        assert_eq!(allocator.allocate(2, 100, None).unwrap(), [extent(0, 2)]);
        assert_eq!(allocator.allocate(4, 100, None).unwrap(), [extent(9, 4)]);
    }

    #[test]
    fn a_blob_continues_where_it_was_if_possible() {
        let mut allocator = ClusterAllocator::new([extent(0, 2), extent(10, 1), extent(13, 1)]).unwrap();
        assert_eq!(allocator.allocate(2, 100, Some(2)).unwrap(), [extent(2, 2)]);
        assert_eq!(allocator.allocate(2, 100, Some(14)).unwrap(), [extent(14, 2)]);
    }

    #[test]
    fn space_is_divided_only_when_the_disk_is_almost_full() {
        let mut allocator = ClusterAllocator::new([extent(2, 1), extent(6, 1)]).unwrap();
        assert_eq!(allocator.allocate(6, 8, None).unwrap(), [extent(3, 3), extent(0, 2), extent(7, 1)]);
        assert!(allocator.allocate(1, 8, None).is_none());
    }

    #[test]
    fn released_space_is_free_only_after_the_commit() {
        let mut allocator = ClusterAllocator::new([extent(0, 4), extent(4, 1)]).unwrap();
        allocator.release(&[extent(0, 4)]);
        assert_eq!(allocator.used(), 1);
        assert_eq!(allocator.allocate(1, 100, None).unwrap(), [extent(5, 1)]);
        allocator.complete_commit();
        assert_eq!(allocator.allocate(1, 100, None).unwrap(), [extent(0, 1)]);
    }

    #[test]
    fn free_space_at_the_end_is_forgotten() {
        let mut allocator = ClusterAllocator::new([extent(0, 2), extent(2, 3)]).unwrap();
        allocator.release(&[extent(2, 3)]);
        allocator.complete_commit();
        assert_eq!((allocator.end(), allocator.used()), (2, 2));
    }

    #[test]
    fn overlapping_ranges_are_rejected() {
        assert!(matches!(ClusterAllocator::new([extent(0, 3), extent(2, 1)]), Err(Error::Corrupted(_))));
    }
}
