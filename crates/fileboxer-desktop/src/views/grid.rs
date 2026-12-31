//! Where the entries of the list go, for every way to show them.

use std::ops::Range;

use crate::settings::ViewMode;

/// The height of the rows with details.
pub const ROW_HEIGHT: f32 = 28.0;

/// Cells of the same size in lanes, which are rows or columns. Only the cells that are visible need to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The width of a cell.
    pub width: f32,
    /// The height of a cell.
    pub height: f32,
    /// Whether it scrolls sideways.
    pub is_sideways: bool,
    count: usize,
    per_lane: usize,
}

impl Grid {
    /// Arranges a number of entries in the size of the list.
    pub fn new(mode: ViewMode, (width, height): (f32, f32), count: usize) -> Self {
        let (cell_width, cell_height) = match mode {
            ViewMode::LargeIcons => (112.0, 108.0),
            ViewMode::SmallIcons | ViewMode::List => (200.0, 26.0),
            ViewMode::Tiles => (250.0, 56.0),
            ViewMode::Details => (width.max(1.0), ROW_HEIGHT),
        };
        let is_sideways = mode == ViewMode::List;
        let space = if is_sideways { height / cell_height } else { width / cell_width };
        Self { width: cell_width, height: cell_height, is_sideways, count, per_lane: whole(space).max(1) }
    }

    fn lane_length(&self) -> f32 {
        if self.is_sideways { self.width } else { self.height }
    }

    fn lanes(&self) -> usize {
        self.count.div_ceil(self.per_lane)
    }

    /// The width and height of all the cells.
    #[allow(clippy::cast_precision_loss)]
    pub fn size(&self) -> (f32, f32) {
        let (lanes, per_lane) = (self.lanes() as f32, self.per_lane as f32);
        if self.is_sideways {
            (lanes * self.width, per_lane * self.height)
        } else {
            (per_lane * self.width, lanes * self.height)
        }
    }

    /// Where a cell is.
    #[allow(clippy::cast_precision_loss)]
    pub fn position(&self, cell: usize) -> (f32, f32) {
        let (lane, place) = ((cell / self.per_lane) as f32, (cell % self.per_lane) as f32);
        if self.is_sideways {
            (lane * self.width, place * self.height)
        } else {
            (place * self.width, lane * self.height)
        }
    }

    /// The cells that are visible after scrolling some pixels.
    pub fn visible(&self, scrolled: f32, length: f32) -> Range<usize> {
        let first = whole(scrolled / self.lane_length());
        let last = whole((scrolled + length) / self.lane_length()) + 1;
        (first * self.per_lane).min(self.count)..(last * self.per_lane).min(self.count)
    }

    /// How much to scroll to see a cell, if it is not visible.
    #[allow(clippy::cast_precision_loss)]
    pub fn reveal(&self, cell: usize, scrolled: f32, length: f32) -> Option<f32> {
        let start = (cell / self.per_lane) as f32 * self.lane_length();
        let end = start + self.lane_length();
        if start < scrolled {
            Some(start)
        } else if end > scrolled + length {
            Some((end - length).min(start))
        } else {
            None
        }
    }

    /// How many cells a key moves, forward or backwards.
    #[allow(clippy::cast_possible_wrap)]
    pub fn distance(&self, key: &str, length: f32) -> Option<isize> {
        let lane = self.per_lane as isize;
        let page = whole(length / self.lane_length()).max(1) as isize * lane;
        let (across, along) = if self.is_sideways { (lane, 1) } else { (1, lane) };
        Some(match key {
            "up" => -along,
            "down" => along,
            "left" if across != along || self.per_lane > 1 => -across,
            "right" if across != along || self.per_lane > 1 => across,
            "pageup" => -page,
            "pagedown" => page,
            "home" => isize::MIN,
            "end" => isize::MAX,
            _ => return None,
        })
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(value: f32) -> usize {
    value.max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_only_draw_what_is_visible() {
        let grid = Grid::new(ViewMode::Details, (500.0, 280.0), 3000);
        assert_eq!(grid.size(), (500.0, 3000.0 * ROW_HEIGHT));
        assert_eq!(grid.visible(0.0, 280.0), 0..11);
        assert_eq!(grid.visible(28.0 * 2995.0, 280.0), 2995..3000);
        assert_eq!(grid.distance("down", 280.0), Some(1));
        assert_eq!(grid.distance("right", 280.0), None);
        assert_eq!(grid.distance("pagedown", 280.0), Some(10));
    }

    #[test]
    fn icons_wrap() {
        let grid = Grid::new(ViewMode::LargeIcons, (350.0, 300.0), 7);
        assert_eq!(grid.position(4), (112.0, 108.0));
        assert_eq!(grid.size(), (336.0, 324.0));
        assert_eq!(grid.visible(110.0, 100.0), 3..6);
        assert_eq!((grid.distance("down", 300.0), grid.distance("left", 300.0)), (Some(3), Some(-1)));
    }

    #[test]
    fn a_list_goes_sideways() {
        let grid = Grid::new(ViewMode::List, (500.0, 104.0), 9);
        assert_eq!(grid.position(5), (200.0, 26.0));
        assert_eq!(grid.size(), (600.0, 104.0));
        assert_eq!((grid.distance("down", 500.0), grid.distance("right", 500.0)), (Some(1), Some(4)));
    }

    #[test]
    fn only_what_is_hidden_needs_scrolling() {
        let grid = Grid::new(ViewMode::Details, (500.0, 280.0), 100);
        assert_eq!(grid.reveal(5, 0.0, 280.0), None);
        assert_eq!(grid.reveal(10, 0.0, 280.0), Some(28.0));
        assert_eq!(grid.reveal(2, 280.0, 280.0), Some(56.0));
        // Before the list has a size, the start is good enough.
        assert_eq!(grid.reveal(3, 0.0, 0.0), Some(84.0));
    }

    #[test]
    fn no_size_and_no_entries_are_possible() {
        let grid = Grid::new(ViewMode::Tiles, (0.0, 0.0), 0);
        assert_eq!((grid.size().1, grid.visible(0.0, 0.0)), (0.0, 0..0));
    }
}
