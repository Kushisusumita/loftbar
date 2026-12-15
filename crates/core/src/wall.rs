//! Laying tiles of unlike heights as a wall: columns of one width, each tile put on
//! top of whichever column is lowest. Nothing here knows what a tile shows; it is told
//! how tall each one stands for its width, and answers where it goes.
//!
//! A tile's place depends on nothing but the tiles before it, so a wall of thousands is
//! laid in one pass of additions, and what comes into view is found by halving: the
//! tops of the tiles never go back.

use std::ops::Range;

/// Where one tile stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub column: u16,
    /// From the top of the wall to the top of the tile.
    pub top: f32,
    pub height: f32,
}

impl Placed {
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wall {
    pub placed: Vec<Placed>,
    /// From the top of the wall to the bottom of its lowest tile.
    pub height: f32,
    /// The height of its tallest tile: how far above a line a tile that crosses it can begin.
    tallest: f32,
    /// Where each group of the wall begins, from the top of the wall: the top of the
    /// room kept for its name. Empty for a wall that is not in groups.
    pub tops: Vec<f32>,
}

impl Wall {
    /// Lays one tile for each of `shapes`, in their order. A shape is how tall a tile
    /// stands, in thousandths of its width.
    pub fn lay(shapes: impl IntoIterator<Item = u16>, columns: usize, column_w: f32, gap: f32) -> Self {
        Self::lay_in_groups(shapes, &[], 0.0, columns, column_w, gap)
    }

    /// The same, with the tiles in groups: the tile at each of `firsts`, which rise,
    /// begins one. A group begins below everything before it, right across the wall,
    /// under `name` of room for what it is called.
    pub fn lay_in_groups(
        shapes: impl IntoIterator<Item = u16>,
        firsts: &[usize],
        name: f32,
        columns: usize,
        column_w: f32,
        gap: f32,
    ) -> Self {
        let mut heights = vec![0.0f32; columns.clamp(1, usize::from(u16::MAX))];
        let shapes = shapes.into_iter();
        let mut placed = Vec::with_capacity(shapes.size_hint().0);
        let mut tallest = 0.0f32;
        let (mut tops, mut firsts) = (Vec::with_capacity(firsts.len()), firsts.iter().peekable());
        for (index, shape) in shapes.enumerate() {
            if firsts.next_if_eq(&&index).is_some() {
                let level = heights.iter().copied().fold(0.0f32, f32::max);
                tops.push(level);
                heights.fill(level + name);
            }
            // The lowest column takes it; of several as low, the first.
            let (column, top) = heights.iter().copied().enumerate().fold((0, f32::MAX), |low, at| if at.1 < low.1 { at } else { low });
            let height = (column_w * f32::from(shape) / 1000.0).round().max(1.0);
            heights[column] = top + height + gap;
            tallest = tallest.max(height);
            placed.push(Placed { column: column as u16, top, height });
        }
        let height = heights.iter().fold(0.0f32, |most, h| most.max(h - gap)).max(0.0);
        Self { placed, height, tallest, tops }
    }

    /// The tiles that may show between `top` and `bottom`: every tile that does is
    /// among them, and few that do not.
    pub fn near(&self, top: f32, bottom: f32) -> Range<usize> {
        let from = self.placed.partition_point(|tile| tile.top + self.tallest < top);
        let to = self.placed.partition_point(|tile| tile.top < bottom);
        from..to.max(from)
    }

    /// The first tile that begins at `y` or below it.
    pub fn first_from(&self, y: f32) -> Option<usize> {
        let at = self.placed.partition_point(|tile| tile.top < y);
        (at < self.placed.len()).then_some(at)
    }

    /// The tile over the one at `index`, in its column.
    pub fn above(&self, index: usize) -> Option<usize> {
        let column = self.placed.get(index)?.column;
        self.placed[..index].iter().rposition(|tile| tile.column == column)
    }

    /// The tile under the one at `index`, in its column.
    pub fn below(&self, index: usize) -> Option<usize> {
        let column = self.placed.get(index)?.column;
        self.placed[index + 1..].iter().position(|tile| tile.column == column).map(|after| index + 1 + after)
    }

    /// The tile nearest to a page away from the one at `index`, down or up: the first
    /// that begins a page lower, or the last that begins a page higher.
    pub fn a_page_from(&self, index: usize, page: f32, down: bool) -> Option<usize> {
        let from = self.placed.get(index)?.top;
        let last = self.placed.len() - 1;
        Some(if down {
            self.first_from(from + page).unwrap_or(last)
        } else {
            self.placed.partition_point(|tile| tile.top <= from - page).saturating_sub(1)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tiles a hundred wide in three columns, four apart.
    fn wall(shapes: &[u16]) -> Wall {
        Wall::lay(shapes.iter().copied(), 3, 100.0, 4.0)
    }

    fn at(wall: &Wall, index: usize) -> (u16, f32, f32) {
        let tile = wall.placed[index];
        (tile.column, tile.top, tile.height)
    }

    #[test]
    fn a_group_begins_below_everything_before_it_under_room_for_its_name() {
        // Three tiles, then a group of two more, then a group of one, in three columns.
        let wall = Wall::lay_in_groups([1000, 500, 2000, 1000, 1000, 500], &[0, 3, 5], 30.0, 3, 100.0, 4.0);
        assert_eq!(wall.tops, [0.0, 234.0, 368.0], "each below the lowest tile before it, the gap kept");
        assert_eq!([at(&wall, 0), at(&wall, 1), at(&wall, 2)], [(0, 30.0, 100.0), (1, 30.0, 50.0), (2, 30.0, 200.0)]);
        assert_eq!([at(&wall, 3), at(&wall, 4)], [(0, 264.0, 100.0), (1, 264.0, 100.0)], "the columns begin level again");
        assert_eq!(at(&wall, 5), (0, 398.0, 50.0));
        assert_eq!(wall.height, 448.0);
        // The tops still never go back: what is in view is found by halving.
        assert!(wall.placed.windows(2).all(|pair| pair[0].top <= pair[1].top));
        assert_eq!(wall.near(300.0, 380.0), 3..5);
        assert!(Wall::lay([1000, 500], 3, 100.0, 4.0).tops.is_empty());
    }

    #[test]
    fn a_tile_stands_as_tall_as_its_shape_makes_it_for_the_width_of_a_column() {
        let wall = wall(&[1000, 500, 2000]);
        assert_eq!([at(&wall, 0).2, at(&wall, 1).2, at(&wall, 2).2], [100.0, 50.0, 200.0]);
    }

    #[test]
    fn the_first_tiles_fill_the_columns_from_the_left() {
        let wall = wall(&[1000, 500, 2000]);
        assert_eq!([at(&wall, 0).0, at(&wall, 1).0, at(&wall, 2).0], [0, 1, 2]);
        assert!(wall.placed.iter().all(|tile| tile.top == 0.0));
    }

    #[test]
    fn each_further_tile_goes_on_the_lowest_column() {
        // After the first three the columns stand at 100, 50 and 200.
        let wall = wall(&[1000, 500, 2000, 1000, 300, 1000]);
        assert_eq!(at(&wall, 3), (1, 54.0, 100.0), "the second column was lowest; a gap is kept under its tile");
        assert_eq!(at(&wall, 4), (0, 104.0, 30.0), "then the first");
        assert_eq!(at(&wall, 5), (0, 138.0, 100.0), "which is lowest still");
        assert_eq!(wall.height, 238.0, "to the bottom of the lowest tile, with no gap after it");
    }

    #[test]
    fn of_columns_equally_low_the_leftmost_is_taken() {
        let wall = wall(&[1000, 1000, 1000, 500]);
        assert_eq!(at(&wall, 3).0, 0);
    }

    #[test]
    fn the_tops_of_the_tiles_never_go_back() {
        let shapes: Vec<u16> = (0..500).map(|n| 450 + (n * 7919 % 1950) as u16).collect();
        let wall = Wall::lay(shapes, 5, 136.0, 4.0);
        assert!(wall.placed.windows(2).all(|pair| pair[0].top <= pair[1].top));
    }

    #[test]
    fn every_tile_that_shows_in_a_stretch_of_the_wall_is_among_those_named_for_it() {
        let shapes: Vec<u16> = (0..400).map(|n| 450 + (n * 104_729 % 1950) as u16).collect();
        let wall = Wall::lay(shapes, 4, 120.0, 4.0);
        for top in [0.0, 37.0, 500.0, 4321.0, wall.height - 300.0] {
            let bottom = top + 300.0;
            let near = wall.near(top, bottom);
            let shows = |tile: &Placed| tile.bottom() > top && tile.top < bottom;
            let missed = wall.placed.iter().enumerate().filter(|(index, tile)| shows(tile) && !near.contains(index)).count();
            assert_eq!(missed, 0, "from {top}");
            assert!(near.len() < 60, "and not the whole wall: {} of {}", near.len(), wall.placed.len());
        }
    }

    #[test]
    fn up_and_down_stay_in_the_column() {
        let wall = wall(&[1000, 500, 2000, 1000, 300, 1000]);
        assert_eq!(wall.below(0), Some(4), "the first column holds the first, the fifth and the sixth");
        assert_eq!(wall.below(4), Some(5));
        assert_eq!(wall.below(5), None);
        assert_eq!(wall.above(5), Some(4));
        assert_eq!(wall.above(3), Some(1));
        assert_eq!(wall.above(0), None);
    }

    #[test]
    fn a_page_away_is_the_tile_that_begins_a_page_lower_or_higher() {
        let shapes = [1000u16; 30];
        let wall = Wall::lay(shapes, 3, 100.0, 4.0);
        // Rows of three begin every 104.
        assert_eq!(wall.a_page_from(0, 300.0, true), Some(9), "the first tile of the row that begins at 312");
        assert_eq!(wall.a_page_from(29, 300.0, true), Some(29), "from the end there is nowhere further");
        assert_eq!(wall.a_page_from(29, 300.0, false), Some(20), "the last tile of the row that begins at 624");
        assert_eq!(wall.a_page_from(1, 300.0, false), Some(0));
    }

    #[test]
    fn an_empty_wall_has_no_height_and_names_nothing() {
        let wall = wall(&[]);
        assert_eq!((wall.height, wall.near(0.0, 100.0), wall.first_from(0.0)), (0.0, 0..0, None));
    }
}
