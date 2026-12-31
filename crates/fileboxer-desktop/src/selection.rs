//! Which entries of a list are selected.

use std::{collections::BTreeSet, ops::RangeInclusive};

/// The selected positions of a list, and how clicks and keys change them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    selected: BTreeSet<usize>,
    /// Where a range starts.
    anchor: usize,
    /// The position that has the focus.
    cursor: Option<usize>,
}

impl Selection {
    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// How many positions are selected.
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// Whether a position is selected.
    pub fn contains(&self, position: usize) -> bool {
        self.selected.contains(&position)
    }

    /// The selected positions, in order.
    pub fn iter(&self) -> impl Iterator<Item = usize> {
        self.selected.iter().copied()
    }

    /// The first selected position.
    pub fn first(&self) -> Option<usize> {
        self.selected.first().copied()
    }

    /// The position that has the focus.
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Selects nothing.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Selects some positions.
    pub fn set(&mut self, positions: impl IntoIterator<Item = usize>) {
        self.selected = positions.into_iter().collect();
        self.cursor = self.selected.first().copied();
        self.anchor = self.cursor.unwrap_or_default();
    }

    /// Selects only one position.
    pub fn select(&mut self, position: usize) {
        self.set([position]);
    }

    /// Adds or removes a position.
    pub fn toggle(&mut self, position: usize) {
        if !self.selected.remove(&position) {
            self.selected.insert(position);
        }
        self.anchor = position;
        self.cursor = Some(position);
    }

    /// Selects everything between the last position that was selected alone and another.
    pub fn extend_to(&mut self, position: usize) {
        self.selected = range(self.anchor, position).collect();
        self.cursor = Some(position);
    }

    /// Moves the focus a number of positions, forward or backwards, in a list with a length.
    pub fn move_by(&mut self, distance: isize, length: usize, extend: bool) {
        let Some(last) = length.checked_sub(1) else {
            return;
        };
        let position = match self.cursor {
            Some(cursor) => cursor.saturating_add_signed(distance).min(last),
            None if distance == isize::MAX => last,
            None => 0,
        };
        if extend && self.cursor.is_some() {
            self.extend_to(position);
        } else {
            self.select(position);
        }
    }
}

fn range(first: usize, second: usize) -> RangeInclusive<usize> {
    first.min(second)..=first.max(second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected(selection: &Selection) -> Vec<usize> {
        selection.iter().collect()
    }

    #[test]
    fn a_range_starts_where_the_last_click_was() {
        let mut selection = Selection::default();
        selection.select(4);
        selection.extend_to(2);
        assert_eq!(selected(&selection), [2, 3, 4]);
        selection.extend_to(5);
        assert_eq!(selected(&selection), [4, 5]);
        selection.toggle(1);
        selection.toggle(4);
        assert_eq!(selected(&selection), [1, 5]);
    }

    #[test]
    fn keys_stay_inside_the_list() {
        let mut selection = Selection::default();
        selection.move_by(1, 0, false);
        assert!(selection.is_empty());
        selection.move_by(1, 3, false);
        assert_eq!(selected(&selection), [0]);
        selection.move_by(10, 3, true);
        assert_eq!((selected(&selection), selection.cursor()), (vec![0, 1, 2], Some(2)));
        selection.move_by(-1, 3, false);
        assert_eq!(selected(&selection), [1]);
        selection.clear();
        selection.move_by(isize::MAX, 3, false);
        assert_eq!(selected(&selection), [2]);
    }
}
