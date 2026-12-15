//! The folder window: what is inside the open panel folder.

use crate::color::Rgba;
use crate::config::{Behavior, Position, SortBy, ViewMode};
use crate::geom::{Rect, Size};
use crate::i18n::{Strings, fill};
use crate::icons::Icon;
use crate::menu::{Crumb, crumbs};
use std::ops::Range;

use crate::model::{Entry, Folder, Group, GroupKey, SIZE_STEPS};
use crate::names::split_ext;
use crate::scene::{BODY, BODY_MEDIUM, BODY_STRONG, Builder, DropInto, EditSlot, Enter, Fx, HAlign, HoverKind, Paint};
use crate::scene::{SMALL, ScrollInfo, TITLE, TextMeasure, TextStyle, Weight};
use crate::state::{AppState, Ask, Key, Listing, OpenFolder, Surface};
use crate::target::Target;
use crate::update::{MoveBlock, move_block};
use crate::view::{Frame, PANEL_GAP, Pill, SCREEN_MARGIN, panel, scroll_bar, scroll_bar_under, text_button};
use crate::wall::Wall;

const PAD: f32 = 14.0;
const HEADER: f32 = 36.0;
const HEADER_GAP: f32 = 8.0;
const MIN_COLUMN: f32 = 92.0;
pub(crate) const TILE_GAP: f32 = 4.0;
/// How strongly the accent shows under an entry that is picked out.
const PICKED: f32 = 0.3;
/// How much of an entry that Windows hides is left to see.
const HIDDEN: f32 = 0.55;
/// How much is left to see of an entry that was cut and waits to be pasted elsewhere.
const CUT: f32 = 0.5;
/// And of what a search found for the words before, while the new ones are looked for.
const STALE: f32 = 0.45;
/// A tile of the smallest icons, and what a tile of any size has around its picture:
/// the room over it, and the name and the room under it.
const TILE_H: f32 = 74.0;
const TILE_AROUND: f32 = 34.0;
/// What a search found says, on a line more, where it lies.
const FOUND_TILE_H: f32 = 90.0;
const GRID_MAX_H: f32 = 386.0;
/// The narrowest the window is: its header holds the path, the button that copies it,
/// and the buttons of the window, with room left to read the name of the folder.
const MIN_WIDTH: f32 = 440.0;
const WIDE_MIN_WIDTH: f32 = 604.0;
/// Past this many entries the window opens wide.
const WIDE_FROM: usize = 12;
const MOVE_BAR: f32 = 48.0;
const NOTE_H: f32 = 82.0;
/// The line at the bottom that says how much there is, as File Explorer's does.
const STATUS_H: f32 = 18.0;
const STATUS_GAP: f32 = 6.0;
const BOTTOM_PAD: f32 = 10.0;
const DIALOG_W: f32 = 330.0;
/// In the smallest tile: the side of the box an icon from File Explorer is drawn in,
/// of the icon the program draws for a folder, and of a picture of a picture.
const FILE_ICON: f32 = 32.0;
const FOLDER_GLYPH: f32 = 28.0;
const THUMBNAIL: f32 = 40.0;
/// The most a grid of tiles larger than the smallest may take of the window's height.
const GRID_MAX_H_LARGE: f32 = 412.0;
/// The largest tiles the window of a usual width has room for.
const WIDE_ICONS: f32 = 100.0;
/// In a table: the titles over the lines, and the least the window is wide.
const TITLES_H: f32 = 28.0;
const DETAILS_WIDTH: f32 = 660.0;
/// The path ends this far before the buttons of the header.
const CRUMB_END: f32 = 8.0;
/// Of the name of the folder one is in, this much is kept in view whatever the path.
const CURRENT_MIN: f32 = 96.0;
/// How tall the field stands that a search is typed into.
const SEARCH_FIELD: f32 = 32.0;
/// The side of the button after the path that copies it.
const COPY_PATH: f32 = 26.0;
/// How far below the top of its tile a picture begins.
const PICTURE_TOP: f32 = 4.0;
/// The wall of pictures: the least a column is ever wide, the corners of a tile, the
/// most of the window's height the wall takes, and the least the window is wide.
const MOSAIC_COLUMN_LEAST: f32 = 64.0;
const MOSAIC_RADIUS: f32 = 7.0;
const MOSAIC_MAX_H: f32 = 540.0;
const MOSAIC_WIDTH: f32 = 724.0;
/// The strip a picture's name is written on while the pointer is over it.
const MOSAIC_NAME_H: f32 = 26.0;
/// The shapes of the tiles that stand in while a directory is being read, over and
/// over, and how many of them are laid at the most.
const STAND_INS: [u16; 9] = [1300, 760, 1000, 1480, 620, 1150, 880, 1640, 700];
const STAND_INS_MOST: usize = 40;
/// A wall is not shown before the pictures at its top have told their sizes, so that
/// it does not shift under the eye. This many entries count as its top.
const WALL_TOP: usize = 48;
/// The view in columns: how many directories are shown side by side, the room between
/// two columns, the least height of a column, and the least the window is wide.
const PANES_SHOWN: usize = 3;
const PANE_GAP: f32 = 16.0;
const PANE_MIN_H: f32 = 252.0;
const COLUMNS_WIDTH: f32 = 780.0;
/// The list: the least a column of names is wide, and the strip under the columns its
/// scroll bar lies in.
const LIST_COLUMN: f32 = 196.0;
const LIST_BAR: f32 = 10.0;
/// The room the name of a group takes over its entries, and how it is written.
const GROUP_H: f32 = 30.0;
const GROUP: TextStyle = TextStyle::new(12.0, Weight::Semibold);
const CRUMB: TextStyle = TextStyle::new(14.0, Weight::Regular);
/// The folder a found entry lies in, under its name.
const PLACE: TextStyle = TextStyle::new(11.0, Weight::Regular);
const CRUMB_CURRENT: TextStyle = TextStyle::new(14.0, Weight::Semibold);

#[derive(Clone, Debug, PartialEq)]
pub struct FlyoutLayout {
    /// The window on screen.
    pub rect: Rect,
    pub columns: usize,
    pub column_w: f32,
    /// Viewport of the grid inside the window.
    pub grid: Rect,
    pub scroll: ScrollInfo,
    /// From the top of one row of tiles to the top of the next.
    pub pitch: f32,
    /// In a list: how many names stand in a column. They run down it and on into the
    /// next column to the right, and it is sideways that the window scrolls: `scroll`
    /// and `columns` are then counted across, the latter being the columns in view.
    pub list_rows: Option<usize>,
    /// Where the groups stand that the entries are gathered into, one for each of the
    /// groups on show; empty when they are not grouped.
    pub sections: Vec<Section>,
    /// Where every tile stands when the entries are laid as a wall of pictures.
    pub wall: Option<Wall>,
    /// The columns of the view in columns, from the left: the directories on the way
    /// down, the one the window is in last. Empty in every other view.
    pub panes: Vec<PaneLayout>,
    dialog: Option<Rect>,
}

/// A group of entries as it is laid out: which entries it holds, and where its name
/// stands before them.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub first: usize,
    pub count: usize,
    /// From the top of what is laid out to the top of the name, where groups stand one
    /// under another.
    pub top: f32,
    /// In a list: the place of the name among the lines, counted down the columns.
    pub slot: usize,
}

/// One column of the view in columns.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneLayout {
    /// How many parts down from the panel folder its directory lies.
    pub level: usize,
    /// Where its entries are drawn, in the window.
    pub rect: Rect,
    pub scroll: ScrollInfo,
}

impl FlyoutLayout {
    /// The group the entry at `index` stands in, and which of the groups that is.
    fn section_of(&self, index: usize) -> Option<(usize, &Section)> {
        let after = self.sections.partition_point(|section| section.first <= index);
        after.checked_sub(1).map(|at| (at, &self.sections[at]))
    }

    /// In a list: the place of the entry at `index` among the lines, counted down the
    /// columns. The names of groups take places too.
    fn slot_of(&self, index: usize) -> usize {
        self.section_of(index).map_or(index, |(_, section)| section.slot + 1 + index - section.first)
    }

    /// In a list: the entry at the place `slot`, of `count`; for a place that holds
    /// the name of a group, the first entry of the group, and for one left empty at the
    /// foot of a column, the entry before it.
    fn entry_at(&self, slot: usize, count: usize) -> usize {
        let after = self.sections.partition_point(|section| section.slot <= slot);
        let entry = match after.checked_sub(1).map(|at| &self.sections[at]) {
            Some(section) => section.first + slot.saturating_sub(section.slot + 1).min(section.count.saturating_sub(1)),
            None if self.sections.is_empty() => slot,
            None => 0,
        };
        entry.min(count.saturating_sub(1))
    }

    /// From where what is laid out begins to where the tile at `index` begins and ends,
    /// along the way the window scrolls: down, or across in a list.
    fn span(&self, index: usize) -> (f32, f32) {
        if let Some(wall) = &self.wall {
            return wall.placed.get(index).map_or((0.0, 0.0), |tile| (tile.top, tile.bottom()));
        }
        if let Some(rows) = self.list_rows {
            let left = (self.slot_of(index) / rows.max(1)) as f32 * (self.column_w + TILE_GAP);
            return (left, left + self.column_w);
        }
        let columns = self.columns.max(1);
        let top = match self.section_of(index) {
            Some((_, section)) => section.top + GROUP_H + ((index - section.first) / columns) as f32 * self.pitch,
            None => (index / columns) as f32 * self.pitch,
        };
        (top, top + self.pitch - TILE_GAP)
    }

    /// How far from where what is laid out begins the tile at `index` begins, along the
    /// way the window scrolls. For the first entries of a group that is where the name
    /// of the group begins: they are shown with it over them.
    pub fn start_of(&self, index: usize) -> f32 {
        match self.section_of(index) {
            Some((_, section)) if self.list_rows.is_none() && index - section.first < self.columns.max(1) => section.top,
            _ => self.span(index).0,
        }
    }

    /// The tile of the entry at `index`, in the window, at the given scroll.
    pub fn tile(&self, index: usize, scroll: f32) -> Rect {
        let (start, end) = self.span(index);
        if let Some(rows) = self.list_rows.map(|rows| rows.max(1)) {
            let line = (self.slot_of(index) % rows) as f32;
            return Rect::new(self.grid.x + start - scroll, self.grid.y + line * self.pitch, self.column_w, self.pitch - TILE_GAP);
        }
        let column = match &self.wall {
            Some(wall) => wall.placed.get(index).map_or(0, |tile| usize::from(tile.column)),
            None => self.section_of(index).map_or(index, |(_, section)| index - section.first) % self.columns.max(1),
        };
        let x = self.grid.x + column as f32 * (self.column_w + TILE_GAP);
        Rect::new(x, self.grid.y + start - scroll, self.column_w, end - start)
    }

    /// Where the name of a group stands, in the window, at the given scroll: across the
    /// window over its entries, or in a list on a line of its own before them.
    pub fn name_of(&self, section: &Section, scroll: f32) -> Rect {
        match self.list_rows.map(|rows| rows.max(1)) {
            Some(rows) => {
                let left = (section.slot / rows) as f32 * (self.column_w + TILE_GAP);
                let top = (section.slot % rows) as f32 * self.pitch;
                Rect::new(self.grid.x + left - scroll, self.grid.y + top, self.column_w, self.pitch - TILE_GAP)
            }
            None => Rect::new(self.grid.x, self.grid.y + section.top - scroll, self.grid.w, GROUP_H),
        }
    }

    /// The scroll nearest to `scroll` at which the entry at `index` is wholly in view,
    /// or as much of it as the window holds, from its top.
    pub fn scroll_showing(&self, index: usize, scroll: f32) -> f32 {
        let (top, bottom) = (self.start_of(index), self.span(index).1);
        let page = if self.list_rows.is_some() { self.grid.w } else { self.grid.h };
        let wanted = if top < scroll { top } else { scroll.max(bottom - page).min(top) };
        wanted.clamp(0.0, self.scroll.max)
    }

    /// The entry the keyboard goes to from the one at `index`, of `count`, when an
    /// arrow or a paging key is pressed. In rows it moves by rows; in a wall of
    /// pictures up and down keep to the column.
    pub fn step(&self, index: usize, count: usize, key: Key) -> usize {
        let (last, columns) = (count.saturating_sub(1), self.columns.max(1));
        let at = index.min(last);
        let page_rows = (self.grid.h / self.pitch.max(1.0)).floor().max(1.0) as usize;
        if let Some(rows) = self.list_rows.map(|rows| rows.max(1)) {
            // Down a column and up it one name at a time; sideways a column at a time,
            // and a page is the columns in view.
            let (slot, end) = (self.slot_of(at), self.slot_of(last));
            return match key {
                Key::Up => at.saturating_sub(1),
                Key::Down => (at + 1).min(last),
                Key::Left if slot >= rows => self.entry_at(slot - rows, count),
                // To the same line of the next column, or to the last name there is one.
                Key::Right if slot / rows < end / rows => self.entry_at((slot + rows).min(end), count),
                Key::PageUp => self.entry_at(slot.saturating_sub(rows * columns), count),
                Key::PageDown => self.entry_at((slot + rows * columns).min(end), count),
                Key::Home => 0,
                Key::End => last,
                _ => at,
            };
        }
        let down = matches!(key, Key::Down | Key::PageDown);
        match (key, &self.wall) {
            (Key::Left, _) => at.saturating_sub(1),
            (Key::Right, _) => (at + 1).min(last),
            (Key::Home, _) => 0,
            (Key::End, _) => last,
            (Key::Up, Some(wall)) => wall.above(at).unwrap_or(at),
            (Key::Down, Some(wall)) => wall.below(at).unwrap_or(at),
            (Key::PageUp, Some(wall)) => wall.a_page_from(at, self.grid.h, false).unwrap_or(at),
            (Key::PageDown, Some(wall)) => wall.a_page_from(at, self.grid.h, true).unwrap_or(at).min(last),
            // Rows that stand in groups are walked a row at a time, from group to group.
            (Key::Up | Key::Down, None) if !self.sections.is_empty() => self.a_row_from(at, down),
            (Key::PageUp | Key::PageDown, None) if !self.sections.is_empty() => (0..page_rows).fold(at, |at, _| self.a_row_from(at, down)),
            (Key::Up, None) if at >= columns => at - columns,
            (Key::Down, None) if at + columns <= last => at + columns,
            (Key::PageUp, None) => at.saturating_sub(page_rows * columns),
            (Key::PageDown, None) => (at + page_rows * columns).min(last),
            _ => at,
        }
    }

    /// In rows that stand in groups: the entry over the one at `index`, or under it.
    /// Past the first or the last row of a group it is in the group before or after,
    /// in the same column, or in the last that row has.
    fn a_row_from(&self, index: usize, down: bool) -> usize {
        let columns = self.columns.max(1);
        let Some((at, section)) = self.section_of(index) else { return index };
        let (local, end) = (index - section.first, section.first + section.count - 1);
        let column = local % columns;
        if down {
            if (local / columns + 1) * columns < section.count {
                return (index + columns).min(end);
            }
            return self.sections.get(at + 1).map_or(index, |next| next.first + column.min(next.count.saturating_sub(1)));
        }
        if local >= columns {
            return index - columns;
        }
        at.checked_sub(1).map(|before| &self.sections[before]).map_or(index, |before| {
            let row = before.count.saturating_sub(1) / columns;
            (before.first + row * columns + column).min(before.first + before.count.saturating_sub(1))
        })
    }

    /// The first entry that begins in view at `scroll`, of `count`.
    pub fn first_in_view(&self, scroll: f32, count: usize) -> usize {
        let columns = self.columns.max(1);
        let first = match (&self.wall, self.list_rows) {
            (Some(wall), _) => wall.first_from(scroll).unwrap_or(0),
            (None, Some(rows)) => self.entry_at(((scroll / (self.column_w + TILE_GAP).max(1.0)).ceil() as usize) * rows, count),
            (None, None) if self.sections.is_empty() => ((scroll / self.pitch.max(1.0)).ceil() as usize) * columns,
            (None, None) => {
                let begins = |section: &Section| {
                    let row = ((scroll - section.top - GROUP_H) / self.pitch.max(1.0)).ceil().max(0.0) as usize;
                    (row * columns < section.count).then(|| section.first + row * columns)
                };
                self.sections.iter().find_map(begins).unwrap_or(0)
            }
        };
        first.min(count.saturating_sub(1))
    }

    /// The entries that may show at `scroll`, of `count`, as runs of their places among
    /// those on show: every entry that shows is in one, and few that do not. Not for a
    /// wall of pictures, which names its own.
    fn in_view(&self, scroll: f32, count: usize) -> Vec<Range<usize>> {
        let columns = self.columns.max(1);
        if let Some(rows) = self.list_rows.map(|rows| rows.max(1)) {
            let stride = self.column_w + TILE_GAP;
            let (from, to) =
                ((scroll / stride).floor().max(0.0) as usize * rows, ((scroll + self.grid.w) / stride).ceil().max(0.0) as usize * rows);
            if self.sections.is_empty() {
                return std::iter::once(from.min(count)..to.min(count)).collect();
            }
            // Of every group, the entries whose places lie among those in view.
            let within = |section: &Section| {
                let begins = section.slot + 1;
                let (a, b) = (from.max(begins), to.min(begins + section.count));
                (a < b).then(|| section.first + a - begins..section.first + b - begins)
            };
            return self.sections.iter().filter_map(within).collect();
        }
        // The rows that show of a run of `rows` rows that begins `top` down.
        let rows_in = |top: f32, rows: usize| {
            let first = ((scroll - top) / self.pitch).floor().max(0.0) as usize;
            let last = (((scroll + self.grid.h - top) / self.pitch).ceil().max(0.0) as usize).min(rows);
            first.min(last)..last
        };
        if self.sections.is_empty() {
            let rows = rows_in(0.0, rows_of(count, columns));
            return std::iter::once((rows.start * columns).min(count)..(rows.end * columns).min(count)).collect();
        }
        let within = |section: &Section| {
            let rows = rows_in(section.top + GROUP_H, rows_of(section.count, columns));
            let (a, b) = ((rows.start * columns).min(section.count), (rows.end * columns).min(section.count));
            (a < b).then(|| section.first + a..section.first + b)
        };
        self.sections.iter().filter_map(within).collect()
    }
}

fn rows_of(count: usize, columns: usize) -> usize {
    count.div_ceil(columns.max(1))
}

/// How the entries are laid out, which goes by the view chosen: the sizes of a tile
/// and of what is drawn in it, or lines of a table.
#[derive(Clone, Copy, Debug)]
struct Tiling {
    /// The least width of a column of tiles.
    min_column: f32,
    height: f32,
    /// A file's icon, a folder's drawn icon, and the picture a picture shows of itself.
    icon: f32,
    glyph: f32,
    picture: f32,
    /// The most the entries may take of the window's height.
    max_h: f32,
    /// One entry to a line, as wide as the window.
    lines: bool,
    /// Pictures laid as a wall: every tile as tall as its picture makes it.
    wall: bool,
    /// Names down a column and on into the next: a line each, a column wide.
    list: bool,
}

/// Whether a wall of pictures is not to be shown yet: of the pictures at its top that
/// tell their sizes, none has been read. A wall is laid by those sizes; shown before
/// them, it would shift as they came in. What is read a moment later, for a picture
/// that turned up in a folder already on show, shifts only that picture.
fn wall_waits(s: &AppState, open: &OpenFolder) -> bool {
    // Where no pictures are shown, no sizes are read and there is nothing to wait for.
    if !s.behavior.thumbnails {
        return false;
    }
    let mut top = open.shown().iter().take(WALL_TOP).filter(|entry| entry.tells_its_size()).peekable();
    top.peek().is_some() && top.all(|entry| entry.pixels == (0, 0))
}

/// The side of the square a picture of `pixels` has to be fitted into for it to cover
/// `tile` both ways. A picture in the tile's own proportions needs the tile's longer
/// side; a strip that shows only its middle needs more, for its short side to reach
/// across. A picture of unknown size is taken to have the tile's proportions.
fn covering(pixels: (u32, u32), tile: Rect) -> f32 {
    let longer = tile.w.max(tile.h);
    if pixels.0 == 0 || pixels.1 == 0 {
        return longer;
    }
    let tall = pixels.1 as f32 / pixels.0 as f32;
    (tile.w * tall.max(1.0)).max(tile.h * (1.0 / tall).max(1.0)).max(longer).ceil()
}

/// How tall the tile of an entry stands in the wall, in thousandths of its width.
fn shape_of(entry: &Entry) -> u16 {
    if entry.wall != 0 { entry.wall } else { entry.shape() }
}

fn tiling(s: &AppState, open: &OpenFolder) -> Tiling {
    // What a search found says under its name where it lies.
    let found = if open.searched() { FOUND_TILE_H - TILE_H } else { 0.0 };
    let (line, small) = (s.behavior.density.line(), s.behavior.density.icon());
    match s.behavior.view {
        // Everything in a tile grows with the room it keeps for a picture: the tile
        // itself, the icon of a file, the icon drawn for a folder.
        ViewMode::Icons => {
            let side = s.behavior.icon_size.as_f32();
            let grown = side - THUMBNAIL;
            Tiling {
                min_column: (side + 32.0).max(MIN_COLUMN),
                height: side + TILE_AROUND + found,
                icon: (FILE_ICON + grown * 8.0 / 15.0).round(),
                glyph: (FOLDER_GLYPH + grown * 0.4).round(),
                picture: side,
                // The largest tiles get the height of the wall of pictures: two rows
                // of them and the beginning of a third.
                max_h: if side > WIDE_ICONS {
                    MOSAIC_MAX_H
                } else if grown > 0.0 {
                    GRID_MAX_H_LARGE
                } else {
                    GRID_MAX_H
                },
                lines: false,
                wall: false,
                list: false,
            }
        }
        ViewMode::List if !open.searched() => Tiling {
            min_column: LIST_COLUMN,
            height: line,
            icon: small,
            glyph: small - 2.0,
            picture: small,
            max_h: GRID_MAX_H,
            lines: false,
            wall: false,
            list: true,
        },
        // A column is a list of lines. What a search finds, in that view and in the
        // list, is shown as a table: it comes from many directories at once, and a
        // table has room to say which.
        ViewMode::Details | ViewMode::Columns | ViewMode::List => Tiling {
            min_column: 0.0,
            height: line,
            icon: small,
            glyph: small - 2.0,
            picture: small,
            max_h: GRID_MAX_H,
            lines: true,
            wall: false,
            list: false,
        },
        // The height of a tile is its picture's own; what is not a picture shows its
        // icon in a tile of one shape.
        ViewMode::Mosaic => Tiling {
            min_column: MOSAIC_COLUMN_LEAST,
            height: MOSAIC_COLUMN_LEAST,
            icon: 40.0,
            glyph: 36.0,
            picture: 0.0,
            max_h: MOSAIC_MAX_H,
            lines: false,
            wall: true,
            list: false,
        },
    }
}

/// Where the columns of the table lie in a line that starts at `x` and is `w` wide: the
/// name takes what the others leave.
struct Columns {
    name: Rect,
    modified: Rect,
    kind: Rect,
    size: Rect,
}

fn columns(x: f32, y: f32, w: f32, h: f32) -> Columns {
    // The line ends with room for the button that opens an entry's menu.
    let end = x + w - 30.0;
    let size = Rect::new(end - 78.0, y, 78.0, h);
    let kind = Rect::new(size.x - 8.0 - 150.0, y, 150.0, h);
    let modified = Rect::new(kind.x - 8.0 - 124.0, y, 124.0, h);
    let name = Rect::new(x + 36.0, y, (modified.x - 10.0 - x - 36.0).max(40.0), h);
    Columns { name, modified, kind, size }
}

/// The field a name is retyped in, in a line: over the name, and tall enough to type
/// in however close the lines stand.
fn name_field(name: Rect, line: Rect) -> Rect {
    let height = (line.h - 4.0).max(22.0);
    Rect::new(name.x - 6.0, line.y + ((line.h - height) / 2.0).round(), name.w + 6.0, height)
}

/// Where `groups` stand. In a wall of pictures the wall has put them; in rows and in
/// lines one group follows another down the window; in a list the name of each takes a
/// line among the names of its entries.
fn sections(groups: &[Group], wall: Option<&Wall>, list_rows: Option<usize>, columns: usize, pitch: f32) -> Vec<Section> {
    let (mut top, mut slot) = (0.0, 0);
    let place = |(at, group): (usize, &Group)| {
        let mut section = Section { first: group.first, count: group.count, top, slot };
        match (wall, list_rows) {
            (Some(wall), _) => section.top = wall.tops.get(at).copied().unwrap_or_default(),
            (None, Some(rows)) => {
                // A name is not left alone at the foot of a column, its entries at the
                // head of the next: it goes over with them.
                if rows > 1 && slot % rows == rows - 1 {
                    section.slot += 1;
                }
                slot = section.slot + 1 + group.count;
            }
            (None, None) => top += GROUP_H + rows_of(group.count, columns) as f32 * pitch,
        }
        section
    };
    groups.iter().enumerate().map(place).collect()
}

/// What a group is called, in the language in use.
fn group_title(key: &GroupKey, s: &AppState) -> String {
    let (t, lang) = (s.t(), s.lang());
    let unnamed = || "—".to_owned();
    match key {
        GroupKey::Folders => t.tab_folders.to_owned(),
        GroupKey::Files => t.section_files.to_owned(),
        GroupKey::Figures => "0–9".to_owned(),
        GroupKey::Letter(letter) => letter.to_string(),
        GroupKey::Signs => "#".to_owned(),
        GroupKey::Month(year, month) => lang.month(*year, i64::from(*month)),
        GroupKey::Kind(name) | GroupKey::Attributes(name) if !name.is_empty() => name.clone(),
        GroupKey::Pixels(width, height) if *width > 0 && *height > 0 => format!("{width} × {height}"),
        GroupKey::Undated | GroupKey::Kind(_) | GroupKey::Attributes(_) | GroupKey::Pixels(..) => unnamed(),
        // A step of size is named by where it begins and where the next one does.
        GroupKey::Size(step) => {
            let begins = |at: usize| lang.size(SIZE_STEPS[at.min(SIZE_STEPS.len() - 1)]);
            match usize::from(*step) {
                0 => lang.size(0),
                1 => format!("< {}", begins(1)),
                step if step >= SIZE_STEPS.len() => format!("> {}", begins(step - 1)),
                step => format!("{} – {}", begins(step - 1), begins(step)),
            }
        }
    }
}

/// The names of the groups in view, each before its entries: what the group is called,
/// how many entries it holds, and a rule out to the edge.
fn group_names(b: &mut Builder, s: &AppState, open: &OpenFolder, l: &FlyoutLayout, scroll: f32, clip: usize) {
    let pal = b.pal;
    for (at, (section, group)) in l.sections.iter().zip(open.shown_groups()).enumerate() {
        let rect = l.name_of(section, scroll);
        if !rect.intersects(&l.grid) {
            continue;
        }
        let key = Target::Deco(28_000 + (at % 2_000) as u16);
        b.begin_group(&key, rect, Some(clip));
        // The name belongs to what is under it: it is set low in the room it has.
        let line = Rect::new(rect.x + 6.0, rect.y + (rect.h - GROUP.line() - 4.0).max(0.0).min(rect.h / 2.0), rect.w - 12.0, GROUP.line());
        let (title, count) = (group_title(&group.key, s), group.count.to_string());
        let count_w = b.width(&count, SMALL);
        let title_w = b.width(&title, GROUP).min((line.w - count_w - 30.0).max(0.0));
        b.part(
            &key,
            Rect { w: title_w, ..line },
            Paint::Text { text: title, style: GROUP, color: pal.fg, align: HAlign::Start, wrap: false },
        );
        let counted = Rect::new(line.x + title_w + 8.0, line.y, count_w, line.h);
        b.part(&key, counted, Paint::Text { text: count, style: SMALL, color: pal.fg2, align: HAlign::Start, wrap: false });
        let rule =
            Rect::new(counted.right() + 10.0, (line.y + line.h / 2.0).round(), (line.right() - counted.right() - 10.0).max(0.0), 1.0);
        b.part(&key, rule, Paint::Fill { color: pal.line, radius: 0.0 });
        b.end_group();
    }
}

fn grid_height(count: usize, columns: usize, tile: f32) -> f32 {
    let rows = rows_of(count, columns) as f32;
    (rows * tile + (rows - 1.0).max(0.0) * TILE_GAP).max(0.0)
}

/// What the question about deleting says under its title: one thing for a file, another
/// for a folder, a third for several entries together.
fn ask_text(open: &OpenFolder, ask: &Ask, t: &Strings) -> &'static str {
    match ask.names.as_slice() {
        [name] if open.listing.entries().iter().any(|e| &e.name == name && e.is_dir()) => t.delete_folder_text,
        [_] => t.delete_file_text,
        _ => t.delete_many_text,
    }
}

fn dialog_size(b: &dyn TextMeasure, width: f32, text: &str) -> Size {
    let w = DIALOG_W.min(width - 32.0);
    let para = b.measure(text, BODY, Some(w - 36.0)).h.ceil();
    Size::new(w, 18.0 + 22.0 + 10.0 + para + 10.0 + 36.0 + 10.0 + 36.0 + 18.0)
}

pub fn layout(s: &AppState, measure: &dyn TextMeasure) -> Option<FlyoutLayout> {
    let open = s.open.as_ref()?;
    let pl = panel::layout(s, measure);
    let tab = pl.tab_rect(open.tab, pl.clamped_scroll(s.strip_scroll))?.shifted(pl.window.x, pl.window.y);
    // While the directory is being read, room is kept for what is expected in it.
    let loading = matches!(open.listing, Listing::Loading) && !open.searched();
    let searching = open.search.as_ref().filter(|search| open.searched() && search.found.is_none());
    let count = match searching {
        Some(search) => search.keep,
        None if loading => open.expected,
        None => open.shown().len(),
    };

    let kind = tiling(s, open);
    // Columns show directories; what a search found is not one.
    let in_panes = s.behavior.view == ViewMode::Columns && !open.searched();
    // Large tiles and a table need room whatever the folder holds.
    let min_w = match s.behavior.view {
        ViewMode::Icons if kind.picture <= THUMBNAIL && count <= WIDE_FROM => MIN_WIDTH,
        ViewMode::Icons if kind.picture <= WIDE_ICONS => WIDE_MIN_WIDTH,
        ViewMode::Icons => MOSAIC_WIDTH,
        ViewMode::Details | ViewMode::List => DETAILS_WIDTH,
        ViewMode::Mosaic => MOSAIC_WIDTH,
        ViewMode::Columns if in_panes => COLUMNS_WIDTH,
        ViewMode::Columns => DETAILS_WIDTH,
    };
    let vertical = pl.vertical;
    let width = if vertical { min_w } else { tab.w.max(min_w) }.min(s.screen.w - 2.0 * SCREEN_MARGIN);
    let inner = width - 2.0 * PAD;
    let columns = if kind.lines {
        1
    } else if kind.wall {
        // As many as were chosen, for as long as a column keeps a width worth looking at.
        let most = (((inner + TILE_GAP) / (MOSAIC_COLUMN_LEAST + TILE_GAP)).floor() as usize).max(1);
        usize::from(s.behavior.mosaic_columns.get()).min(most)
    } else {
        (((inner + TILE_GAP) / (kind.min_column + TILE_GAP)).floor() as usize).max(1)
    };
    let column_w = (inner - TILE_GAP * (columns as f32 - 1.0)) / columns as f32;

    let (x, y) = match s.look.position {
        Position::Top => {
            // Under the tab; hugging its right edge instead when there is more room on that side.
            let (right_room, left_room) = (s.screen.w - tab.x, tab.right());
            let x = if right_room < 620.0 && left_room > right_room { tab.right() - width } else { tab.x };
            (x, pl.window.bottom() + PANEL_GAP)
        }
        Position::Left => (pl.window.right() + PANEL_GAP, pl.window.y + pl.bar.y),
        Position::Right => (pl.window.x - PANEL_GAP - width, pl.window.y + pl.bar.y),
    };
    let x = x.clamp(SCREEN_MARGIN, (s.screen.w - SCREEN_MARGIN - width).max(SCREEN_MARGIN));

    // A wall is laid from what is on show; while that is still on its way, from tiles
    // that stand in for it, so that the window has the room it will need.
    let standing_in = loading || searching.is_some() || (kind.wall && wall_waits(s, open));
    // The groups the entries stand in, once the entries are all there to be laid out.
    // Groups that do not cover what is on show are not its groups, and are passed over.
    let groups = if standing_in || in_panes { &[] } else { open.shown_groups() };
    let groups = if groups.iter().map(|group| group.count).sum::<usize>() == count { groups } else { &[] };
    let wall = kind.wall.then(|| {
        if standing_in {
            Wall::lay(STAND_INS.iter().copied().cycle().take(count.min(STAND_INS_MOST)), columns, column_w, TILE_GAP)
        } else {
            let firsts: Vec<usize> = groups.iter().map(|group| group.first).collect();
            Wall::lay_in_groups(open.shown().iter().map(shape_of), &firsts, GROUP_H, columns, column_w, TILE_GAP)
        }
    });
    // A table has the titles of its columns over it.
    let body_top = PAD + HEADER + HEADER_GAP + if kind.lines && count > 0 && !in_panes { TITLES_H } else { 0.0 };
    // A list has its scroll bar under it.
    let under = if kind.list { LIST_BAR } else { 0.0 };
    let tail = under + if s.moving.is_some() { 10.0 + MOVE_BAR } else { 0.0 } + STATUS_GAP + STATUS_H + BOTTOM_PAD;
    let room = (s.screen.h - SCREEN_MARGIN - y - body_top - tail).max(TILE_H);
    // A list fills a column with as many names as the window may be tall, then the
    // next: few names make a short window, many make it scroll sideways.
    let pitch = kind.height + TILE_GAP;
    // The names of groups stand on lines of their own among the names of entries.
    let list_rows =
        kind.list.then(|| (count + groups.len()).clamp(1, (((kind.max_h.min(room) + TILE_GAP) / pitch).floor() as usize).max(1)));
    let sections = sections(groups, wall.as_ref(), list_rows, columns, pitch);
    let content = match (&wall, list_rows, sections.last()) {
        (Some(wall), _, _) => wall.height,
        (None, Some(rows), _) => grid_height(rows, 1, kind.height),
        (None, None, Some(last)) => last.top + GROUP_H + grid_height(last.count, columns, kind.height),
        (None, None, None) => grid_height(count, columns, kind.height),
    };
    // How far a list reaches to the right, all its columns counted.
    let across = list_rows.map(|rows| {
        let places = sections.last().map_or(count, |last| last.slot + 1 + last.count);
        places.div_ceil(rows).max(1) as f32 * (column_w + TILE_GAP) - TILE_GAP
    });
    // Columns stand side by side, the last of them the directory the window is in. All
    // are as tall as the longest needs, within what a window may take.
    let depth = open.rel.len();
    let shown = if in_panes { depth.saturating_sub(PANES_SHOWN - 1)..depth + 1 } else { 0..0 };
    let rows = |level: usize| if level == depth { count } else { open.panes.get(level).map_or(0, |pane| pane.listing.entries().len()) };
    let tallest = shown.clone().map(|level| grid_height(rows(level), 1, kind.height)).fold(0.0f32, f32::max);
    let viewport = match (in_panes, count) {
        (true, _) => tallest.max(PANE_MIN_H).min(kind.max_h).min(room),
        (false, 0) => NOTE_H,
        (false, _) => content.min(kind.max_h).min(room),
    };
    let pane_w = ((inner - PANE_GAP * (PANES_SHOWN as f32 - 1.0)) / PANES_SHOWN as f32).floor();
    let panes: Vec<PaneLayout> = shown
        .clone()
        .enumerate()
        .map(|(at, level)| {
            let rect = Rect::new(PAD + at as f32 * (pane_w + PANE_GAP), body_top, pane_w, viewport);
            let max = (grid_height(rows(level), 1, kind.height) - viewport).max(0.0);
            PaneLayout { level, rect, scroll: ScrollInfo { max, page: viewport } }
        })
        .collect();
    // The entries of the directory the window is in lie in the last column.
    let here = panes.last().map(|pane| (pane.rect, pane.scroll));
    let column_w = here.map_or(column_w, |(rect, _)| rect.w);
    let mut height = body_top + viewport + tail;

    let asking = open.ask.as_ref().map(|ask| dialog_size(measure, width, ask_text(open, ask, s.t())));
    if let Some(size) = asking {
        height = height.max(size.h + 32.0);
    }
    let dialog = asking.map(|size| Rect::new(((width - size.w) / 2.0).round(), ((height - size.h) / 2.0).round(), size.w, size.h));

    Some(FlyoutLayout {
        rect: Rect::new(x, y, width, height),
        columns,
        column_w,
        grid: here.map_or(Rect::new(PAD, body_top, inner, viewport), |(rect, _)| rect),
        scroll: match (here, across) {
            (Some((_, scroll)), _) => scroll,
            (None, Some(across)) => ScrollInfo { max: (across - inner).max(0.0), page: inner },
            (None, None) => ScrollInfo { max: (content - viewport).max(0.0), page: viewport },
        },
        pitch,
        list_rows,
        sections,
        wall,
        panes,
        dialog,
    })
}

pub fn scroll_info(s: &AppState, measure: &dyn TextMeasure) -> ScrollInfo {
    layout(s, measure).map(|l| l.scroll).unwrap_or_default()
}

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Option<Frame> {
    let open = s.open.as_ref()?;
    let folder = s.folder(open.tab)?;
    let l = layout(s, measure)?;
    let pal = s.palette();
    let (w, h) = (l.rect.w, l.rect.h);
    let mut b = Builder::new(Size::new(w, h), &pal, measure);
    b.set_scroll(l.scroll);
    b.set_enter(Enter::Drop);
    // Under another folder it is another window, as far as the eye is concerned.
    b.set_turn(open.tab.0 + 1);

    // The ground is the same from one directory to the next, so that it can grow and
    // shrink to the new size instead of jumping to it.
    let whole = Rect::new(0.0, 0.0, w, h);
    let glass = Paint::Glass { tint: pal.tint.alpha(pal.win_alpha), blur: pal.blur, radius: pal.radius, light: pal.light };
    b.part(&Target::Flyout, whole, glass).glide = true;
    b.part(&Target::Flyout, whole, Paint::Stroke { color: Rgba::WHITE.alpha(0.06), radius: pal.radius, width: 1.0 }).glide = true;
    let sheen = Rect::new(pal.radius, 0.0, (w - 2.0 * pal.radius).max(0.0), 1.0);
    b.part(&Target::Flyout, sheen, Paint::Fill { color: Rgba::WHITE.alpha(0.16), radius: 0.0 }).glide = true;
    b.hit(Target::Flyout, whole, None);
    // Files let go on the window go into the directory it shows; over a folder in it,
    // into that folder. Not while something else is being settled in the window.
    let quiet = open.ask.is_none() && open.rename.is_none() && s.moving.is_none() && s.takes_drops();
    let takes_files = matches!(open.listing, Listing::Ready(_)) && quiet;
    if let Some(dir) = s.open_dir().filter(|dir| takes_files && s.takes(dir)) {
        b.drop_spot(&Target::Flyout, whole, None, DropInto::Dir(dir));
    }
    if s.dropping_on(Surface::Flyout) == Some(&Target::Flyout) {
        // The window lights up along its edge: this is where they would land.
        let lit = Paint::Stroke { color: pal.accent_fill, radius: (pal.radius - 1.0).max(0.0), width: 2.0 };
        b.begin_group(&Target::Flyout, whole, None).enter = Some(Enter::Fade);
        b.part(&Target::Flyout, whole.inset(1.0, 1.0), lit);
        b.end_group();
    }
    b.set_generation(open.generation);

    let t = s.t();
    header(&mut b, open, folder, w, &s.behavior, t);
    let kind = tiling(s, open);
    if kind.lines && l.grid.y > PAD + HEADER + HEADER_GAP {
        titles(&mut b, s, &l);
    }
    // The entries themselves: in rows, in lines, or as a wall of pictures, which waits
    // behind its stand-ins until the pictures at its top have told their sizes.
    let tiles = |b: &mut Builder| match &l.wall {
        Some(_) if wall_waits(s, open) => skeleton(b, &l, kind, open.expected),
        Some(wall) => mosaic(b, s, open, folder, &l, wall),
        None => grid(b, s, open, folder, &l),
    };
    if !l.panes.is_empty() {
        panes(&mut b, s, open, folder, &l);
    }
    match (&open.search, &open.listing) {
        _ if !l.panes.is_empty() => {}
        // Nothing found yet: stand-ins hold the room what was on show had, and with
        // nothing to go by, words say what is going on.
        (Some(search), _) if open.searched() && search.found.is_none() && search.keep == 0 => note(&mut b, &l, t.searching),
        (Some(search), _) if open.searched() && search.found.is_none() => skeleton(&mut b, &l, kind, search.keep),
        (Some(_), _) if open.searched() && open.shown().is_empty() => note(&mut b, &l, t.found_none),
        (Some(_), _) if open.searched() => tiles(&mut b),
        (_, Listing::Ready(entries)) if entries.is_empty() => note(&mut b, &l, t.folder_empty),
        (_, Listing::Failed(failure)) => note(&mut b, &l, &failure.text(t)),
        (_, Listing::Loading) => skeleton(&mut b, &l, kind, open.expected),
        (_, Listing::Ready(_)) => tiles(&mut b),
    }
    status(&mut b, s, open, &l);
    if s.moving.is_some() {
        move_bar(&mut b, s, &l);
    }
    if let Some(rect) = l.dialog {
        ask_dialog(&mut b, s, open, whole, rect);
    }
    Some(Frame { rect: l.rect, scene: b.finish() })
}

fn icon_button(b: &mut Builder, target: Target, rect: Rect, icon: Icon, stroke: f32) {
    let (fg, radius) = (b.pal.fg, b.pal.control_radius);
    b.button(&target, rect, radius, false, None);
    b.lifting_icon(&target, rect.inset((rect.w - 18.0) / 2.0, (rect.h - 18.0) / 2.0), icon, fg, stroke);
}

fn header(b: &mut Builder, open: &OpenFolder, folder: &Folder, width: f32, wanted: &Behavior, t: &Strings) {
    let pal = b.pal;
    let row = Rect::new(PAD, PAD, width - 2.0 * PAD, HEADER);
    let mut left = row.x;
    let mut right = row.right();
    // The buttons the user has not put away, from the right edge inwards.
    let buttons = [
        (wanted.new_folder_button, Target::NewFolder, Icon::NewDir, 1.6),
        (wanted.sort_button, Target::SortButton, Icon::Sort, 1.7),
        (wanted.view_button, Target::ViewButton, Icon::Grid, 1.6),
    ];
    for (_, target, icon, stroke) in buttons.into_iter().filter(|button| button.0) {
        icon_button(b, target, Rect::new(right - 36.0, row.y, 36.0, 36.0), icon, stroke);
        right -= 38.0;
    }

    if let Some(search) = &open.search {
        // Searching: where the path stood stands one field, with everything that
        // belongs to the search inside it: the glass, the words, the way to keep the
        // search on the panel, and the cross that puts it away.
        let typing = search.typing && open.rename.is_none();
        let field = Rect::new(left, row.y + 2.0, (right - 4.0 - left).max(120.0), SEARCH_FIELD);
        // The field is a shallow well in the glass of the window, as the other controls
        // are: the letters typed into it stand on the glass itself.
        b.part(&Target::SearchButton, field, Paint::Fill { color: pal.well, radius: pal.control_radius });
        // Lit round its edge while it has the keyboard.
        let (edge, thick) = if typing { (pal.accent_fill, 1.5) } else { (pal.line, 1.0) };
        b.part(&Target::SearchButton, field, Paint::Stroke { color: edge, radius: pal.control_radius, width: thick });
        let glass = Rect::new(field.x + 9.0, field.y + ((field.h - 16.0) / 2.0).round(), 16.0, 16.0);
        let ink = if typing { pal.accent } else { pal.fg2 };
        b.part(&Target::SearchButton, glass, Paint::Icon { icon: Icon::Search, color: ink, stroke: 1.9 });

        let inside = |x: f32| Rect::new(x, field.y + 2.0, SEARCH_FIELD - 4.0, SEARCH_FIELD - 4.0);
        let clear = inside(field.right() - SEARCH_FIELD + 2.0);
        // Words that are being looked for can be kept on the panel, unless this is
        // the very search the panel keeps and the window was opened from.
        let kept = folder.query.as_deref().is_some_and(|kept| kept == search.query.trim()) && open.rel.is_empty();
        let pin = inside(clear.x - clear.w);
        let words_end = if open.searched() && !kept { pin.x } else { clear.x };
        let words = Rect::new(glass.right() + 3.0, field.y + 2.0, (words_end - 2.0 - glass.right() - 3.0).max(40.0), field.h - 4.0);
        let hint = fill(t.search_in, &[&folder.title]);
        if typing {
            let slot = EditSlot {
                rect: words,
                text: search.query.clone(),
                style: BODY,
                centered: false,
                fg: pal.fg,
                // No ground is drawn for it; this is what its quieter words are mixed towards.
                bg: pal.tint,
                border: pal.tint,
                select: pal.accent_fill,
                on_select: pal.on_accent,
                bare: true,
                hint,
            };
            b.set_edit(slot);
        } else {
            // A click on the words goes back to typing them.
            b.hit(Target::SearchButton, Rect { w: words_end - field.x, ..field }, None);
            let (said, colour) = if search.query.is_empty() { (hint.as_str(), pal.fg3) } else { (search.query.as_str(), pal.fg) };
            b.label(&Target::SearchButton, words.inset(8.0, 0.0), said, BODY, colour, HAlign::Start);
        }
        if open.searched() && !kept {
            b.button(&Target::SearchPin, pin, pal.control_radius, false, None);
            b.lifting_icon(&Target::SearchPin, pin.inset(6.0, 6.0), Icon::Bookmark, pal.fg2, 1.7);
        }
        b.button(&Target::SearchClear, clear, pal.control_radius, false, None);
        b.lifting_icon(&Target::SearchClear, clear.inset(6.0, 6.0), Icon::Close, pal.fg2, 1.8);
        return;
    }
    if wanted.search_button {
        icon_button(b, Target::SearchButton, Rect::new(right - 36.0, row.y, 36.0, 36.0), Icon::Search, 1.7);
        right -= 38.0;
    }
    right -= 2.0;
    if !open.rel.is_empty() {
        icon_button(b, Target::Back, Rect::new(left, row.y, 36.0, 36.0), Icon::Left, 1.8);
        left += 40.0;
    }

    let (shown, _) = crumbs(&folder.title, &open.rel);
    // The path keeps clear of the buttons, and the folder one is in is never squeezed
    // out by the ones above it: those give way first, down to a few letters each.
    // After the path, the button that copies it.
    let right = right - CRUMB_END - COPY_PATH;
    let wide = |b: &Builder, crumb: &Crumb, cap: f32| match crumb {
        Crumb::Dots => 32.0,
        Crumb::Level { title, current: false, .. } => b.width(title, CRUMB).min(cap) + 12.0,
        Crumb::Level { title, current: true, .. } => b.width(title, CRUMB_CURRENT).min(CURRENT_MIN) + 12.0,
    };
    let chevrons = 16.0 * shown.len().saturating_sub(1) as f32;
    let fits = |b: &Builder, cap: f32| chevrons + shown.iter().map(|crumb| wide(b, crumb, cap)).sum::<f32>() <= right - left;
    let cap = (0..=14).map(|step| 110.0 - 6.0 * step as f32).find(|cap| fits(b, *cap)).unwrap_or(26.0);
    for (index, crumb) in shown.iter().enumerate() {
        if index > 0 {
            let chevron = Rect::new(left, row.y + 11.0, 14.0, 14.0);
            b.deco(chevron, Paint::Icon { icon: Icon::Right, color: pal.fg2, stroke: 1.8 });
            left += 16.0;
        }
        let room = (right - left).max(0.0);
        match crumb {
            Crumb::Dots => {
                let rect = Rect::new(left, row.y + 5.0, 30.0, 26.0);
                b.button(&Target::CrumbDots, rect, pal.control_radius, false, None);
                b.label(&Target::CrumbDots, rect, "…", BODY_STRONG, pal.fg2, HAlign::Center);
                left += 32.0;
            }
            Crumb::Level { title, depth, current: false } => {
                let text_w = b.width(title, CRUMB).min(cap).min((room - 10.0).max(0.0));
                let rect = Rect::new(left, row.y + 5.0, text_w + 10.0, 26.0);
                let target = Target::Crumb(*depth);
                b.button(&target, rect, pal.control_radius, false, None);
                b.label(&target, rect.inset(5.0, 0.0), title, CRUMB, pal.fg2, HAlign::Start);
                left += rect.w + 2.0;
            }
            Crumb::Level { title, depth, current: true } => {
                let text_w = b.width(title, CRUMB_CURRENT).min((room - 10.0).max(0.0));
                let rect = Rect::new(left + 5.0, row.y, text_w, row.h);
                // The place one is in leads nowhere, but the pointer can rest on it:
                // that is where the whole path is said.
                let target = Target::Crumb(*depth);
                b.label(&target, rect, title, CRUMB_CURRENT, pal.fg, HAlign::Start);
                b.hit(target, rect, None);
                left += text_w + 12.0;
            }
        }
    }
    // A small bare glyph, lit only under the pointer.
    let copy = Rect::new(left - 2.0, row.y + 5.0, COPY_PATH, COPY_PATH);
    b.button(&Target::CopyPath, copy, pal.control_radius, false, None);
    b.lifting_icon(&Target::CopyPath, copy.inset(6.0, 6.0), Icon::Copy, pal.fg2, 1.7);
}

/// The line under the grid: how many entries there are, as File Explorer says it in the
/// same place. It gives way to the reason a rename was refused.
fn status(b: &mut Builder, s: &AppState, open: &OpenFolder, l: &FlyoutLayout) {
    let pal = b.pal;
    let refused = open.rename.as_ref().is_some_and(|r| r.error);
    let found = open.search.as_ref().filter(|_| open.searched()).and_then(|search| search.found.as_ref());
    let (text, color) = match (&open.listing, refused, found) {
        (_, true, _) => (format!("{} \\ / : * ? \" < > |", s.t().bad_name), pal.danger),
        _ if open.awaits_an_answer() => (s.t().searching.to_owned(), pal.fg2),
        _ if !open.selected.is_empty() => (fill(s.t().selected_count, &[&open.selected.len().to_string()]), pal.fg),
        (_, _, Some(found)) => (s.lang().objects(found.len()), pal.fg2),
        (Listing::Ready(_), _, _) if !open.searched() => (s.lang().objects(open.total), pal.fg2),
        _ => return,
    };
    let line = Rect::new(l.grid.x + 6.0, l.rect.h - BOTTOM_PAD - STATUS_H, l.grid.w - 12.0, STATUS_H);
    b.deco(line, Paint::Text { text, style: SMALL, color, align: HAlign::Start, wrap: false });
}

/// The titles of the columns of a table. Each orders the folder by what it names; the one
/// it is ordered by says which way.
fn titles(b: &mut Builder, s: &AppState, l: &FlyoutLayout) {
    let (pal, t) = (b.pal, s.t());
    let at = columns(l.grid.x, l.grid.y - TITLES_H, l.grid.w, TITLES_H - 4.0);
    let cells = [
        (SortBy::Name, t.sort_name, at.name, HAlign::Start),
        (SortBy::Modified, t.sort_modified, at.modified, HAlign::Start),
        (SortBy::Type, t.sort_kind, at.kind, HAlign::Start),
        (SortBy::Size, t.sort_size, at.size, HAlign::End),
    ];
    for (by, label, cell, align) in cells {
        let target = Target::Column(by);
        let chosen = s.behavior.sort == by;
        b.button(&target, cell.inset(-6.0, 0.0), pal.control_radius, false, None);
        b.label(&target, cell, label, SMALL, if chosen { pal.fg } else { pal.fg2 }, align);
        if chosen {
            let arrow = if s.behavior.sort_desc { Icon::DownArrow } else { Icon::Up };
            let width = b.width(label, SMALL);
            let x = if align == HAlign::End { cell.right() - width - 16.0 } else { cell.x + width + 4.0 };
            b.part(
                &target,
                Rect::new(x, cell.y + (cell.h - 12.0) / 2.0, 12.0, 12.0),
                Paint::Icon { icon: arrow, color: pal.accent, stroke: 2.0 },
            );
        }
    }
}

/// Stand-ins for the entries of a directory that is still being read, or for what a
/// search has not found yet: as many as `expected`, of those that fit. They come in
/// late, so what is read or found at once never shows them.
fn skeleton(b: &mut Builder, l: &FlyoutLayout, kind: Tiling, expected: usize) {
    let pal = b.pal;
    let clip = b.clip(l.grid);
    if let Some(wall) = &l.wall {
        // A wall of blocks in the shapes pictures come in: what is on its way will
        // stand like this.
        for index in wall.near(0.0, l.grid.h) {
            let rect = l.tile(index, 0.0);
            let key = Target::Deco(30_000 + index as u16);
            b.begin_group(&key, rect, Some(clip)).enter = Some(Enter::Rise { delay_ms: 160 });
            b.part(&key, rect, Paint::Fill { color: pal.well, radius: MOSAIC_RADIUS }).pulse = true;
            b.end_group();
        }
        return;
    }
    let in_view = l.list_rows.unwrap_or_else(|| ((l.grid.h + TILE_GAP) / l.pitch).ceil() as usize) * l.columns;
    let shown = in_view.min(expected);
    for index in 0..shown {
        let rect = l.tile(index, 0.0);
        let key = Target::Deco(30_000 + index as u16);
        b.begin_group(&key, rect, Some(clip)).enter = Some(Enter::Rise { delay_ms: 160 });
        let (glyph, name) = if kind.lines || kind.list {
            let at = columns(rect.x, rect.y, rect.w, rect.h);
            (
                Rect::new(rect.x + 8.0, rect.y + (rect.h - kind.icon) / 2.0, kind.icon, kind.icon),
                Rect::new(at.name.x, rect.y + (rect.h - 10.0) / 2.0, 120.0, 10.0),
            )
        } else {
            let top = PICTURE_TOP + ((kind.picture - kind.icon) / 2.0).round();
            let glyph = Rect::new(rect.x + ((rect.w - kind.icon) / 2.0).round(), rect.y + top, kind.icon, kind.icon);
            (glyph, Rect::new(rect.x + ((rect.w - 56.0) / 2.0).round(), rect.y + PICTURE_TOP + kind.picture + 8.0, 56.0, 10.0))
        };
        b.part(&key, glyph, Paint::Fill { color: pal.well, radius: 6.0 }).pulse = true;
        b.part(&key, name, Paint::Fill { color: pal.well, radius: 5.0 }).pulse = true;
        b.end_group();
    }
}

fn note(b: &mut Builder, l: &FlyoutLayout, text: &str) {
    let fg2 = b.pal.fg2;
    let rect = Rect::new(l.grid.x, l.grid.y, l.grid.w, l.grid.h);
    let size = b.measure.measure(text, BODY, Some(rect.w - 16.0));
    let at = Rect::new(rect.x + 8.0, rect.y + ((rect.h - size.h) / 2.0).round(), rect.w - 16.0, size.h.ceil());
    b.deco(at, Paint::Text { text: text.to_owned(), style: BODY, color: fg2, align: HAlign::Center, wrap: true });
}

/// The entries in columns: the directories on the way down side by side, the one the
/// window is in last. In the last column the entries are what they are in every view;
/// in the others a click on a folder makes it the directory the window is in. Of every
/// column only the lines that show are made.
fn panes(b: &mut Builder, s: &AppState, open: &OpenFolder, folder: &Folder, l: &FlyoutLayout) {
    let (pal, t) = (b.pal, s.t());
    let depth = open.rel.len();
    let carried = s.moving.as_ref();
    let settled = carried.is_none() && open.ask.is_none() && open.rename.is_none() && s.takes_drops();
    let kind = tiling(s, open);
    for (at, pane) in l.panes.iter().enumerate() {
        if at > 0 {
            let rule = Rect::new(pane.rect.x - 2.0, pane.rect.y, 1.0, pane.rect.h);
            b.deco(rule, Paint::Fill { color: pal.line, radius: 0.0 });
        }
        let here = pane.level == depth;
        let above = open.panes.get(pane.level);
        let (listing, scroll) = match above {
            Some(above) if !here => (&above.listing, above.scroll),
            _ => (&open.listing, open.scroll),
        };
        let scroll = scroll.clamp(0.0, pane.scroll.max);
        let clip = b.clip(pane.rect);
        let Some(dir) = s.dir_at(pane.level) else { continue };
        if !here {
            // The ground of the column answers the pointer: the wheel is turned over it.
            b.hit(Target::Pane(pane.level), pane.rect, None);
        }
        let line = |index: usize| Rect::new(pane.rect.x, pane.rect.y + index as f32 * l.pitch - scroll, pane.rect.w, kind.height);
        let entries = match listing {
            Listing::Ready(entries) if !entries.is_empty() => entries,
            Listing::Ready(_) | Listing::Failed(_) => {
                let words = if let Listing::Failed(failure) = listing { failure.text(t) } else { t.folder_empty.to_owned() };
                let at = Rect::new(pane.rect.x + 8.0, pane.rect.y + 10.0, pane.rect.w - 16.0, pane.rect.h - 20.0);
                b.deco(at, Paint::Text { text: words, style: SMALL, color: pal.fg2, align: HAlign::Center, wrap: true });
                continue;
            }
            Listing::Loading => {
                // Lines that stand in for what is being read, as many as are expected.
                let expected = if here { open.expected.max(1) } else { 6 };
                for index in 0..expected.min((pane.rect.h / l.pitch).ceil() as usize) {
                    let rect = line(index);
                    let key = Target::Deco(31_000 + (pane.level as u16) * 64 + index as u16);
                    b.begin_group(&key, rect, Some(clip)).enter = Some(Enter::Rise { delay_ms: 160 });
                    let glyph = Rect::new(rect.x + 8.0, rect.y + (rect.h - kind.icon) / 2.0, kind.icon, kind.icon);
                    b.part(&key, glyph, Paint::Fill { color: pal.well, radius: 6.0 }).pulse = true;
                    let name = Rect::new(rect.x + 36.0, rect.y + (rect.h - 10.0) / 2.0, (rect.w - 72.0).clamp(24.0, 120.0), 10.0);
                    b.part(&key, name, Paint::Fill { color: pal.well, radius: 5.0 }).pulse = true;
                    b.end_group();
                }
                continue;
            }
        };

        let first = (scroll / l.pitch).floor() as usize;
        let last = (((scroll + pane.rect.h) / l.pitch).ceil() as usize).min(entries.len());
        // The folder the way down goes through is marked in the column of its parent.
        let through = open.rel.get(pane.level);
        for (index, entry) in entries.iter().enumerate().take(last).skip(first) {
            let rect = line(index);
            let target = if here { Target::Item(entry.name.clone()) } else { Target::PaneItem(pane.level, entry.name.clone()) };
            let group = b.begin_group(&target, rect, Some(clip));
            group.enter = (here && scroll < 1.0).then(|| Enter::Rise { delay_ms: (index - first).min(10) as u16 * 14 });
            group.fx = if here && open.dying.contains(&entry.name) {
                Some(Fx::Die)
            } else if here && open.rename.as_ref().is_some_and(|r| r.name == entry.name && r.error) {
                Some(Fx::Shake)
            } else if here && open.flash.as_deref() == Some(&entry.name) {
                Some(Fx::Flash)
            } else {
                None
            };

            let path = dir.join(&entry.name);
            let icon = s.icon_of(&dir, entry, folder.icon);
            let itself = carried.is_some_and(|m| m.names.contains(&entry.name) && move_block(m, &dir) == Some(MoveBlock::AlreadyHere));
            let enabled = carried.is_none() || (entry.is_dir() && !itself);
            let fade = if enabled { 1.0 } else { 0.4 }
                * if entry.is_hidden() { HIDDEN } else { 1.0 }
                * if s.is_cut(&dir, &entry.name) { CUT } else { 1.0 };
            let side = if entry.is_dir() && s.picture_of(&dir, entry).is_none() { kind.glyph } else { kind.icon };
            let glyph = Rect::new(rect.x + 8.0 + ((kind.icon - side) / 2.0).round(), rect.y + ((rect.h - side) / 2.0).round(), side, side);
            let picture = match (s.picture_of(&dir, entry), entry.is_dir()) {
                (Some(worn), _) => Paint::FileIcon { path: worn, fallback: icon, color: pal.icon, thumb: true },
                (None, true) => Paint::Icon { icon, color: pal.icon, stroke: 1.5 },
                (None, false) => Paint::FileIcon {
                    path: path.clone(),
                    fallback: icon,
                    color: pal.fg3,
                    thumb: s.behavior.thumbnails && entry.is_picture(),
                },
            };
            // A folder ends in an arrow: there is a column to its right, or would be.
            let arrow = if entry.is_dir() { 18.0 } else { 0.0 };
            let caption = Rect::new(rect.x + 36.0, rect.y, (rect.w - 36.0 - 6.0 - arrow).max(20.0), rect.h);

            if here && let Some(rename) = open.rename.as_ref().filter(|r| r.name == entry.name) {
                b.part(&target, rect, Paint::Fill { color: pal.well, radius: 6.0 });
                b.part(&target, glyph, picture);
                let border = if rename.error { pal.danger } else { pal.accent_fill };
                b.typing_field(Rect::new(caption.x - 6.0, rect.y + 2.0, rect.w - 36.0, rect.h - 4.0), &rename.value, SMALL, false, border);
                b.end_group();
                continue;
            }

            if here && open.selected.contains(&entry.name) {
                b.part(&target, rect, Paint::Fill { color: pal.accent_fill.alpha(PICKED), radius: pal.tile_radius });
            }
            // A folder takes in the files that are let go over it, in whichever column.
            if entry.is_dir() && settled && !(here && open.dying.contains(&entry.name)) && s.takes(&path) {
                b.drop_spot(&target, rect, Some(clip), DropInto::Dir(path));
            }
            if s.dropping_on(Surface::Flyout) == Some(&target) {
                b.part(&target, rect, Paint::Fill { color: pal.accent_fill.alpha(PICKED), radius: pal.tile_radius });
                b.part(&target, rect.inset(1.0, 1.0), Paint::Stroke { color: pal.accent_fill, radius: pal.tile_radius, width: 1.5 });
            }
            if enabled {
                let marked = if here { open.cursor == Some(index) } else { through == Some(&entry.name) };
                b.button(&target, rect, pal.tile_radius, marked, Some(clip));
                if here && let Some(hit) = b.last_hit() {
                    hit.grab = settled && !open.dying.contains(&entry.name);
                }
                let lifts = !matches!(picture, Paint::FileIcon { thumb: true, .. });
                let drawn = b.part(&target, glyph, picture);
                (drawn.opacity, drawn.hover) = (fade, lifts.then(|| (target.clone(), HoverKind::Lift)));
            } else {
                b.part(&target, glyph, picture).opacity = fade;
            }
            let name = entry.shown(s.behavior.extensions).to_owned();
            b.part(&target, caption, Paint::Text { text: name, style: SMALL, color: pal.fg, align: HAlign::Start, wrap: false }).opacity =
                fade;
            if entry.is_dir() {
                let chevron = Rect::new(rect.right() - 6.0 - 12.0, rect.y + ((rect.h - 12.0) / 2.0).round(), 12.0, 12.0);
                b.part(&target, chevron, Paint::Icon { icon: Icon::Right, color: pal.fg2, stroke: 2.2 }).opacity = fade;
            }
            b.end_group();
        }
        if here {
            scroll_bar(b, Surface::Flyout, pane.rect, scroll, pane.scroll);
        } else if pane.scroll.max > 0.0 {
            // How far a column above is turned is shown; it is turned by the wheel.
            let thumb = (pane.rect.h * pane.rect.h / (pane.rect.h + pane.scroll.max)).clamp(28.0f32.min(pane.rect.h), pane.rect.h);
            let top = pane.rect.y + (pane.rect.h - thumb) * (scroll / pane.scroll.max).clamp(0.0, 1.0);
            b.deco(Rect::new(pane.rect.right() + 6.0, top, 4.0, thumb), Paint::Fill { color: pal.active, radius: 2.0 });
        }
    }
}

/// The entries as a wall of pictures. Only the tiles that show are made, however many
/// the folder holds: the wall names them without being walked.
fn mosaic(b: &mut Builder, s: &AppState, open: &OpenFolder, folder: &Folder, l: &FlyoutLayout, wall: &Wall) {
    let pal = b.pal;
    let entries = open.shown();
    let scroll = open.scroll.clamp(0.0, l.scroll.max);
    let clip = b.clip(l.grid);
    let dir = s.open_dir().unwrap_or_default();
    let carried = s.moving.as_ref();
    let settled = carried.is_none() && open.ask.is_none() && open.rename.is_none() && s.takes_drops();
    let kind = tiling(s, open);
    let radius = MOSAIC_RADIUS;
    let near = wall.near(scroll, scroll + l.grid.h);
    let first = near.start;
    group_names(b, s, open, l, scroll, clip);

    for index in near {
        let Some(entry) = entries.get(index) else { break };
        let rect = l.tile(index, scroll);
        if !rect.intersects(&l.grid) {
            continue;
        }
        let target = Target::Item(entry.name.clone());
        let group = b.begin_group(&target, rect, Some(clip));
        group.enter = (scroll < 1.0).then(|| Enter::Rise { delay_ms: (index - first).min(10) as u16 * 14 });
        group.fx = if open.dying.contains(&entry.name) {
            Some(Fx::Die)
        } else if open.rename.as_ref().is_some_and(|r| r.name == entry.name && r.error) {
            Some(Fx::Shake)
        } else if open.flash.as_deref() == Some(&entry.name) {
            Some(Fx::Flash)
        } else {
            None
        };

        // While something is being moved, only folders other than itself can be entered.
        let itself = carried.is_some_and(|m| m.names.contains(&entry.name) && move_block(m, &dir) == Some(MoveBlock::AlreadyHere));
        let enabled = carried.is_none() || (entry.is_dir() && !itself);
        // What Windows hides is shown paler, as File Explorer shows it.
        let fade = if enabled { 1.0 } else { 0.4 }
            * if entry.is_hidden() { HIDDEN } else { 1.0 }
            * if s.is_cut(&dir, &entry.name) { CUT } else { 1.0 }
            * if open.awaits_an_answer() { STALE } else { 1.0 };
        let path = dir.join(&entry.name);
        let icon = s.icon_of(&dir, entry, folder.icon);
        let renamed = open.rename.as_ref().filter(|r| r.name == entry.name);

        let pictured = s.behavior.thumbnails && entry.is_picture();
        if pictured {
            // The picture is the tile: it fills it to the edges.
            let fetch = covering(entry.pixels, rect);
            b.part(&target, rect, Paint::Picture { path: path.clone(), fallback: icon, color: pal.fg3, radius, fetch }).opacity = fade;
        } else {
            // What is not a picture keeps its place in the wall on a quiet ground, with
            // the icon it has everywhere else and its name under it.
            b.part(&target, rect, Paint::Fill { color: pal.well, radius }).opacity = fade;
            let side = if entry.is_dir() && s.picture_of(&dir, entry).is_none() { kind.glyph } else { kind.icon };
            let run = side + 6.0 + SMALL.line();
            let top = rect.y + ((rect.h - run) / 2.0).round();
            let glyph = Rect::new(rect.x + ((rect.w - side) / 2.0).round(), top, side, side);
            let picture = match (s.picture_of(&dir, entry), entry.is_dir()) {
                (Some(worn), _) => Paint::FileIcon { path: worn, fallback: icon, color: pal.icon, thumb: true },
                (None, true) => Paint::Icon { icon, color: pal.icon, stroke: 1.5 },
                (None, false) => Paint::FileIcon { path: path.clone(), fallback: icon, color: pal.fg3, thumb: false },
            };
            let lifts = enabled && !matches!(picture, Paint::FileIcon { thumb: true, .. });
            let drawn = b.part(&target, glyph, picture);
            (drawn.opacity, drawn.hover) = (fade, lifts.then(|| (target.clone(), HoverKind::Lift)));
            if renamed.is_none() {
                let caption = Rect::new(rect.x + 6.0, top + side + 6.0, rect.w - 12.0, SMALL.line());
                let name = Paint::Text {
                    text: entry.shown(s.behavior.extensions).to_owned(),
                    style: SMALL,
                    color: pal.fg,
                    align: HAlign::Center,
                    wrap: false,
                };
                b.part(&target, caption, name).opacity = fade;
            }
        }

        if let Some(rename) = renamed {
            // The name is typed in a field along the bottom of the tile.
            let field = Rect::new(rect.x + 4.0, rect.bottom() - 28.0, rect.w - 8.0, 24.0);
            let border = if rename.error { pal.danger } else { pal.accent_fill };
            b.set_edit(EditSlot {
                rect: field,
                text: rename.value.clone(),
                style: SMALL,
                centered: true,
                fg: pal.fg,
                bg: pal.field(),
                border,
                select: pal.accent_fill,
                on_select: pal.on_accent,
                bare: false,
                hint: String::new(),
            });
            b.end_group();
            continue;
        }

        if open.selected.contains(&entry.name) {
            // Picked out: the accent lies over it and runs round it.
            b.part(&target, rect, Paint::Fill { color: pal.accent_fill.alpha(PICKED), radius });
            b.part(&target, rect.inset(1.0, 1.0), Paint::Stroke { color: pal.accent_fill, radius, width: 2.0 });
        }
        // A folder takes in the files that are let go over it, unless it is among them.
        if entry.is_dir() && settled && !open.dying.contains(&entry.name) && s.takes(&path) {
            b.drop_spot(&target, rect, Some(clip), DropInto::Dir(path));
        }
        if s.dropping_on(Surface::Flyout) == Some(&target) {
            b.part(&target, rect, Paint::Fill { color: pal.accent_fill.alpha(PICKED), radius });
            b.part(&target, rect.inset(1.0, 1.0), Paint::Stroke { color: pal.accent_fill, radius, width: 1.5 });
        }
        if open.cursor == Some(index) {
            // The entry the keyboard is on: a ring, so that the picture stays as it is.
            b.part(&target, rect.inset(1.0, 1.0), Paint::Stroke { color: pal.fg, radius, width: 2.0 });
        }
        if enabled {
            b.button(&target, rect, radius, false, Some(clip));
            if let Some(hit) = b.last_hit() {
                hit.grab = settled && !open.dying.contains(&entry.name);
            }
        }
        if pictured && enabled {
            // A picture says its name while the pointer is on it, on a strip of its own.
            let strip = Rect::new(rect.x + 4.0, rect.bottom() - MOSAIC_NAME_H - 4.0, rect.w - 8.0, MOSAIC_NAME_H);
            if strip.y > rect.y + 4.0 {
                let shows = Some((target.clone(), HoverKind::Highlight));
                b.part(&target, strip, Paint::Fill { color: Rgba::BLACK.alpha(0.62), radius: 6.0 }).hover = shows.clone();
                let words = Paint::Text {
                    text: entry.shown(s.behavior.extensions).to_owned(),
                    style: SMALL,
                    color: Rgba::WHITE,
                    align: HAlign::Center,
                    wrap: false,
                };
                let line = Rect::new(strip.x + 6.0, strip.y + ((strip.h - SMALL.line()) / 2.0).round(), strip.w - 12.0, SMALL.line());
                b.part(&target, line, words).hover = shows;
            }
        }
        if carried.is_none() {
            // The "more" button shows while the tile is hovered and counts as part of it.
            // Over a picture it needs a ground of its own to be seen on.
            let more = Target::ItemMore(entry.name.clone());
            let spot = Rect::new(rect.right() - 28.0, rect.y + 4.0, 24.0, 24.0);
            let shows = Some((target.clone(), HoverKind::Highlight));
            b.part(&more, spot, Paint::Fill { color: Rgba::BLACK.alpha(0.5), radius: 12.0 }).hover = shows.clone();
            b.button(&more, spot, 12.0, false, Some(clip));
            if let Some(hit) = b.last_hit() {
                hit.parent = Some(target.clone());
            }
            b.part(&more, spot.inset(4.0, 4.0), Paint::Icon { icon: Icon::More, color: Rgba::WHITE, stroke: 2.6 }).hover = shows;
        }
        b.end_group();
    }

    scroll_bar(b, Surface::Flyout, l.grid, scroll, l.scroll);
}

fn grid(b: &mut Builder, s: &AppState, open: &OpenFolder, folder: &Folder, l: &FlyoutLayout) {
    let pal = b.pal;
    let entries = open.shown();
    let scroll = open.scroll.clamp(0.0, l.scroll.max);
    let clip = b.clip(l.grid);
    let dir = s.open_dir().unwrap_or_default();
    let carried = s.moving.as_ref();
    // Nothing else is being settled in the window: entries can be carried off and
    // folders can take files in.
    let settled = carried.is_none() && open.ask.is_none() && open.rename.is_none() && s.takes_drops();

    let kind = tiling(s, open);
    group_names(b, s, open, l, scroll, clip);
    // What shows: the rows of tiles between the top of the window and its bottom, or in
    // a list the columns between its sides.
    let shown = l.in_view(scroll, entries.len()).into_iter().flatten().filter_map(|index| Some((index, entries.get(index)?)));
    for (nth, (index, entry)) in shown.enumerate() {
        let rect = l.tile(index, scroll);
        let target = Target::Item(entry.name.clone());
        let group = b.begin_group(&target, rect, Some(clip));
        // A directory just opened comes in one tile after another. What is scrolled into
        // view is simply there: it must keep up with the scroll bar.
        group.enter = (scroll < 1.0).then(|| Enter::Rise { delay_ms: nth.min(10) as u16 * 14 });
        group.fx = if open.dying.contains(&entry.name) {
            Some(Fx::Die)
        } else if open.rename.as_ref().is_some_and(|r| r.name == entry.name && r.error) {
            Some(Fx::Shake)
        } else if open.flash.as_deref() == Some(&entry.name) {
            Some(Fx::Flash)
        } else {
            None
        };

        let icon = s.icon_of(&dir, entry, folder.icon);
        let icon_color = if entry.is_dir() { pal.icon } else { pal.fg3 };
        // Files wear what File Explorer shows for them; folders keep the panel's own icons.
        let native = !entry.is_dir();
        // A picture or a video shows a picture of itself: larger than an icon in a tile,
        // as large as one in a line of a table.
        let thumb = s.behavior.thumbnails && entry.is_picture();
        // A folder the user gave a picture of their own wears that.
        let worn = s.picture_of(&dir, entry);
        let side = if thumb {
            kind.picture
        } else if native || worn.is_some() {
            kind.icon
        } else {
            kind.glyph
        };
        let picture = if let Some(path) = worn {
            Paint::FileIcon { path, fallback: icon, color: icon_color, thumb: true }
        } else if native {
            Paint::FileIcon { path: dir.join(&entry.name), fallback: icon, color: icon_color, thumb }
        } else {
            Paint::Icon { icon, color: icon_color, stroke: 1.5 }
        };
        // Where the picture, the name and the field that renames it go: in a tile one
        // under the other, in a line of a table side by side.
        let cells = kind.lines.then(|| columns(rect.x, rect.y, rect.w, rect.h));
        let (glyph, caption, field, align) = match &cells {
            Some(at) => {
                let glyph = Rect::new(rect.x + 8.0, rect.y + ((rect.h - side) / 2.0).round(), side, side);
                (glyph, at.name, name_field(at.name, rect), HAlign::Start)
            }
            // A line of a list: the icon, then the name as far as the button that opens
            // the entry's menu.
            None if kind.list => {
                let glyph = Rect::new(rect.x + 8.0, rect.y + ((rect.h - side) / 2.0).round(), side, side);
                let name = Rect::new(rect.x + 36.0, rect.y, (rect.w - 36.0 - 28.0).max(20.0), rect.h);
                (glyph, name, name_field(name, rect), HAlign::Start)
            }
            None => {
                // The picture is kept clear of the tile's top edge, so that an upright
                // one does not reach out of the tile; an icon stands in the middle of
                // the room a picture would take.
                let top = PICTURE_TOP + ((kind.picture - side) / 2.0).round();
                let glyph = Rect::new(rect.x + ((rect.w - side) / 2.0).round(), rect.y + top, side, side);
                let under = rect.y + PICTURE_TOP + kind.picture + 4.0;
                (
                    glyph,
                    Rect::new(rect.x + 4.0, under, rect.w - 8.0, 18.0),
                    Rect::new(rect.x + 2.0, under - 3.0, rect.w - 4.0, 24.0),
                    HAlign::Center,
                )
            }
        };

        if let Some(rename) = open.rename.as_ref().filter(|r| r.name == entry.name) {
            b.part(&target, rect, Paint::Fill { color: pal.well, radius: 6.0 });
            b.part(&target, glyph, picture);
            let border = if rename.error { pal.danger } else { pal.accent_fill };
            b.typing_field(field, &rename.value, SMALL, !(kind.lines || kind.list), border);
            b.end_group();
            continue;
        }

        // While something is being moved, only folders other than itself can be entered.
        let itself = carried.is_some_and(|m| m.names.contains(&entry.name) && move_block(m, &dir) == Some(MoveBlock::AlreadyHere));
        let enabled = carried.is_none() || (entry.is_dir() && !itself);
        // What Windows hides is shown paler, as File Explorer shows it.
        let fade = if enabled { 1.0 } else { 0.4 }
            * if entry.is_hidden() { HIDDEN } else { 1.0 }
            * if s.is_cut(&dir, &entry.name) { CUT } else { 1.0 }
            * if open.awaits_an_answer() { STALE } else { 1.0 };
        if open.selected.contains(&entry.name) {
            // Picked out: the accent lies under it, whatever the pointer does.
            b.part(&target, rect, Paint::Fill { color: pal.accent_fill.alpha(PICKED), radius: pal.tile_radius });
        }
        // A folder takes in the files that are let go over it, unless it is among them.
        let path = dir.join(&entry.name);
        // Nor one that is on its way to the Recycle Bin: its tile is still there, fading.
        if entry.is_dir() && settled && !open.dying.contains(&entry.name) && s.takes(&path) {
            b.drop_spot(&target, rect, Some(clip), DropInto::Dir(path));
        }
        if s.dropping_on(Surface::Flyout) == Some(&target) {
            b.part(&target, rect, Paint::Fill { color: pal.accent_fill.alpha(PICKED), radius: pal.tile_radius });
            b.part(&target, rect.inset(1.0, 1.0), Paint::Stroke { color: pal.accent_fill, radius: pal.tile_radius, width: 1.5 });
        }
        if enabled {
            // The entry the keyboard is on is marked the way the open folder is on the panel.
            b.button(&target, rect, pal.tile_radius, open.cursor == Some(index), Some(clip));
            // It can be picked up and carried: to a folder beside it, to a folder of the
            // panel, out of the program altogether.
            if let Some(hit) = b.last_hit() {
                hit.grab = settled && !open.dying.contains(&entry.name);
            }
            // An icon lifts a little under the pointer. A picture fills the room it has:
            // lifted, an upright one would reach out of its tile.
            let lifts = !matches!(picture, Paint::FileIcon { thumb: true, .. });
            let drawn = b.part(&target, glyph, picture);
            (drawn.opacity, drawn.hover) = (fade, lifts.then(|| (target.clone(), HoverKind::Lift)));
        } else {
            b.part(&target, glyph, picture).opacity = fade;
        }
        // In a table what a search found is named with the folders it lies in.
        let name = if kind.lines && !entry.below().is_empty() {
            format!("{}\\{}", entry.below(), entry.shown(s.behavior.extensions))
        } else {
            entry.shown(s.behavior.extensions).to_owned()
        };
        b.part(&target, caption, Paint::Text { text: name, style: SMALL, color: pal.fg, align, wrap: false }).opacity = fade;
        if let Some(at) = &cells {
            let kind_name = if entry.type_name.is_empty() {
                split_ext(entry.leaf()).1.trim_start_matches('.').to_uppercase()
            } else {
                entry.type_name.to_string()
            };
            let size = if entry.is_dir() { String::new() } else { s.lang().size(entry.size) };
            let changed = if entry.modified == 0 { String::new() } else { s.lang().date(entry.modified as i64 + i64::from(entry.zone)) };
            for (cell, text, align) in
                [(at.modified, changed, HAlign::Start), (at.kind, kind_name, HAlign::Start), (at.size, size, HAlign::End)]
            {
                b.part(&target, cell, Paint::Text { text, style: SMALL, color: pal.fg2, align, wrap: false }).opacity = fade;
            }
        } else if !entry.below().is_empty() {
            let line = Rect::new(caption.x, caption.bottom(), caption.w, 16.0);
            let place = Paint::Text { text: entry.below().to_owned(), style: PLACE, color: pal.fg2, align: HAlign::Center, wrap: false };
            b.part(&target, line, place).opacity = if enabled { 0.72 } else { 0.3 };
        }

        if carried.is_none() {
            // The "more" button shows while the tile is hovered and counts as part of it.
            let more = Target::ItemMore(entry.name.clone());
            let spot = if kind.lines || kind.list {
                // In lines that stand close together the button is no taller than its line.
                let side = rect.h.min(24.0);
                Rect::new(rect.right() - 3.0 - side, rect.y + (rect.h - side) / 2.0, side, side)
            } else {
                Rect::new(rect.right() - 26.0, rect.y + 2.0, 24.0, 24.0)
            };
            b.button(&more, spot, pal.control_radius, false, Some(clip));
            if let Some(hit) = b.last_hit() {
                hit.parent = Some(target.clone());
            }
            b.part(&more, spot.inset(4.0, 4.0), Paint::Icon { icon: Icon::More, color: pal.fg, stroke: 2.6 }).hover =
                Some((target.clone(), HoverKind::Highlight));
        }
        b.end_group();
    }

    if l.list_rows.is_some() {
        scroll_bar_under(b, Surface::Flyout, l.grid, scroll, l.scroll);
    } else {
        scroll_bar(b, Surface::Flyout, l.grid, scroll, l.scroll);
    }
}

fn move_bar(b: &mut Builder, s: &AppState, l: &FlyoutLayout) {
    let pal = b.pal;
    let Some(moving) = &s.moving else { return };
    let t = s.t();
    let dir = s.open_dir().unwrap_or_default();
    let bar = Rect::new(PAD, l.grid.bottom() + 10.0, l.grid.w, MOVE_BAR);
    b.begin_group(&Target::MoveHere, bar, None).enter = Some(Enter::Up);
    b.part(&Target::MoveHere, bar, Paint::Fill { color: pal.well, radius: 8.0 });
    b.part(
        &Target::MoveHere,
        Rect::new(bar.x + 12.0, bar.y + 15.0, 18.0, 18.0),
        Paint::Icon { icon: Icon::Move, color: pal.accent, stroke: 1.6 },
    );

    let (label, enabled) = match move_block(moving, &dir) {
        None => (t.move_here, true),
        Some(MoveBlock::AlreadyHere) => (t.move_already, false),
        Some(MoveBlock::IntoItself) => (t.move_into_itself, false),
    };
    let here_w = b.width(label, BODY_STRONG) + 28.0;
    let cancel_w = b.width(t.cancel, BODY_MEDIUM) + 24.0;
    let here = Rect::new(bar.right() - 6.0 - here_w, bar.y + 6.0, here_w, 36.0);
    let cancel = Rect::new(here.x - 8.0 - cancel_w, bar.y + 6.0, cancel_w, 36.0);
    let question = match moving.names.as_slice() {
        [name] => fill(t.move_question, &[name]),
        many => fill(t.move_many_question, &[&s.lang().objects(many.len())]),
    };
    let text = Rect::new(bar.x + 38.0, bar.y, (cancel.x - 8.0 - bar.x - 38.0).max(0.0), bar.h);
    b.label(&Target::MoveHere, text, &question, BODY, pal.fg, HAlign::Start);
    b.end_group();
    text_button(b, Target::MoveCancel, cancel, Pill { label: t.cancel, style: BODY_MEDIUM, fill: None, ink: pal.fg, enabled: true });
    text_button(b, Target::MoveHere, here, Pill { label, style: BODY_STRONG, fill: Some(pal.accent_fill), ink: pal.on_accent, enabled });
}

fn ask_dialog(b: &mut Builder, s: &AppState, open: &OpenFolder, whole: Rect, rect: Rect) {
    let (pal, t, lang) = (b.pal, s.t(), s.lang());
    let Some(ask) = &open.ask else { return };

    b.begin_group(&Target::AskCancel, whole, None).enter = Some(Enter::Fade);
    b.part(&Target::AskCancel, whole, Paint::Fill { color: pal.scrim, radius: pal.radius });
    b.end_group();
    // Everything under the scrim is out of reach.
    b.hit(Target::Flyout, whole, None);

    b.begin_group(&Target::AskConfirm, rect, None).enter = Some(Enter::Up);
    b.part(&Target::AskConfirm, rect, Paint::Fill { color: pal.solid, radius: pal.radius });
    b.part(
        &Target::AskConfirm,
        Rect::new(rect.x + pal.radius, rect.y, (rect.w - 2.0 * pal.radius).max(0.0), 1.0),
        Paint::Fill { color: Rgba::WHITE.alpha(0.14), radius: 0.0 },
    );
    let inner = rect.inset(18.0, 18.0);
    b.part(&Target::AskConfirm, Rect::new(inner.x, inner.y, 22.0, 22.0), Paint::Icon { icon: Icon::Bin, color: pal.danger, stroke: 1.6 });
    let title = match ask.names.as_slice() {
        [name] => fill(t.delete_question, &[open.listing.entries().iter().find(|e| &e.name == name).map_or(name.as_str(), Entry::label)]),
        many => fill(t.delete_many_question, &[&lang.objects(many.len())]),
    };
    b.label(&Target::AskConfirm, Rect::new(inner.x + 32.0, inner.y, inner.w - 32.0, 22.0), &title, TITLE, pal.fg, HAlign::Start);

    let text = ask_text(open, ask, t);
    let para_h = b.measure.measure(text, BODY, Some(inner.w)).h.ceil();
    let mut y = inner.y + 32.0;
    b.part(
        &Target::AskConfirm,
        Rect::new(inner.x, y, inner.w, para_h),
        Paint::Text { text: text.to_owned(), style: BODY, color: pal.fg2, align: HAlign::Start, wrap: true },
    );
    y += para_h + 10.0;
    b.end_group();

    let row = Rect::new(inner.x, y, inner.w, 36.0);
    let check = Target::AskDontAsk;
    b.button(&check, row, pal.control_radius, false, None);
    let box_rect = Rect::new(row.x + 2.0, row.y + 10.0, 16.0, 16.0);
    if ask.dont_ask {
        b.part(&check, box_rect, Paint::Fill { color: pal.accent_fill, radius: 4.0 });
        b.part(&check, box_rect.inset(2.0, 2.0), Paint::Icon { icon: Icon::Check, color: pal.on_accent, stroke: 2.4 });
    } else {
        b.part(&check, box_rect, Paint::Stroke { color: pal.fg2, radius: 4.0, width: 1.5 });
    }
    b.label(&check, Rect::new(row.x + 26.0, row.y, row.w - 26.0, row.h), t.dont_ask, BODY, pal.fg, HAlign::Start);
    y += 46.0;

    let confirm_w = b.width(t.to_trash, BODY_STRONG) + 28.0;
    let cancel_w = b.width(t.cancel, BODY_MEDIUM) + 28.0;
    let confirm = Rect::new(inner.right() - confirm_w, y, confirm_w, 36.0);
    let cancel = Rect::new(confirm.x - 8.0 - cancel_w, y, cancel_w, 36.0);
    text_button(b, Target::AskCancel, cancel, Pill { label: t.cancel, style: BODY_MEDIUM, fill: None, ink: pal.fg, enabled: true });
    let danger = Pill { label: t.to_trash, style: BODY_STRONG, fill: Some(pal.danger_fill), ink: Rgba::WHITE, enabled: true };
    text_button(b, Target::AskConfirm, confirm, danger);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, FolderConfig};
    use crate::i18n::Lang;
    use crate::model::{EntryKind, TabId};
    use crate::scene::testing::MonoMeasure;
    use crate::state::{MoveOp, Rename};

    fn entry(name: &str, kind: EntryKind) -> Entry {
        Entry { name: name.into(), kind, ..Entry::default() }
    }

    fn state(entries: Vec<Entry>, rel: &[&str]) -> AppState {
        let folders = ["Игры", "Работа"]
            .iter()
            .map(|t| FolderConfig {
                path: format!("C:\\{t}").into(),
                title: (*t).into(),
                icon: None,
                pinned: true,
                id: None,
                picture: None,
                query: None,
            })
            .collect();
        let mut s = AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru);
        s.open = Some(OpenFolder {
            tab: TabId(1),
            rel: rel.iter().map(|r| (*r).to_owned()).collect(),
            total: entries.len(),
            listing: Listing::Ready(entries),
            scroll: 0.0,
            rename: None,
            ask: None,
            dying: Vec::new(),
            selected: Vec::new(),
            anchor: None,
            sizing: Default::default(),
            panes: Vec::new(),
            over_pane: None,
            groups: Vec::new(),
            flash: None,
            search: None,
            expected: 0,
            cursor: None,
            pending_cursor: None,
            pending_rename: None,
            generation: 1,
        });
        s
    }

    #[test]
    fn what_is_picked_wears_the_accent_and_the_window_says_how_many() {
        let mut s = state(files(4), &[]);
        let plain = scene(&s);
        let worn = s.palette().accent_fill.alpha(PICKED);
        let accent = |sc: &crate::scene::Scene, name: &str| {
            let target = Target::Item(name.into());
            sc.nodes.iter().any(|n| n.key.target == target && matches!(n.paint, Paint::Fill { color, .. } if color == worn))
        };
        assert!(!accent(&plain, "Файл 01.txt") && plain.has_text(&Lang::Ru.objects(4)));
        s.open.as_mut().expect("open").selected = vec!["Файл 01.txt".into(), "Файл 03.txt".into()];
        let picked = scene(&s);
        assert!(accent(&picked, "Файл 01.txt") && accent(&picked, "Файл 03.txt") && !accent(&picked, "Файл 00.txt"));
        assert!(picked.has_text("Выбрано: 2") && !picked.has_text(&Lang::Ru.objects(4)));
    }

    fn files(count: usize) -> Vec<Entry> {
        (0..count).map(|n| entry(&format!("Файл {n:02}.txt"), EntryKind::File)).collect()
    }

    fn listed(count: usize) -> (AppState, FlyoutLayout) {
        let mut s = state(files(count), &[]);
        s.behavior.view = ViewMode::List;
        let l = layout(&s, &MonoMeasure).expect("open");
        (s, l)
    }

    /// A folder of `counts` entries to a group, gathered by kind, in `view`.
    fn gathered(counts: &[usize], view: ViewMode) -> (AppState, FlyoutLayout) {
        let of = |group: usize, n: usize| Entry {
            type_name: format!("Вид {group}").into(),
            ..entry(&format!("g{group}-{n:02}.txt"), EntryKind::File)
        };
        let entries: Vec<Entry> = counts.iter().enumerate().flat_map(|(group, count)| (0..*count).map(move |n| of(group, n))).collect();
        let mut s = state(entries, &[]);
        (s.behavior.view, s.behavior.group) = (view, crate::config::GroupBy::Type);
        let order = s.behavior.order();
        let open = s.open.as_mut().expect("open");
        open.groups = crate::model::group_entries(open.listing.entries(), order);
        let l = layout(&s, &MonoMeasure).expect("open");
        (s, l)
    }

    #[test]
    fn groups_of_tiles_stand_one_under_another_each_under_its_name() {
        let (s, l) = gathered(&[7, 2, 30], ViewMode::Icons);
        let columns = l.columns;
        assert!((3..7).contains(&columns), "{columns}");
        let (first, second) = (l.sections[0].clone(), l.sections[1].clone());
        assert_eq!((first.top, first.first, first.count), (0.0, 0, 7));
        assert_eq!(second.top, GROUP_H + 7usize.div_ceil(columns) as f32 * l.pitch, "below the rows of the first");
        assert_eq!(l.tile(0, 0.0).y, l.grid.y + GROUP_H);
        assert_eq!((l.tile(7, 0.0).x, l.tile(7, 0.0).y), (l.grid.x, l.grid.y + second.top + GROUP_H), "a group begins a row of its own");
        let scene = scene(&s);
        assert!(scene.has_text("Вид 0") && scene.has_text("Вид 1") && scene.has_text("7") && scene.has_text("30"));
        // Scrolled deep into the third group, neither the first group's name nor its tiles are built.
        let mut deep = s.clone();
        deep.open.as_mut().expect("open").scroll = l.sections[2].top + GROUP_H + 2.0 * l.pitch;
        let scene = build(&deep, &MonoMeasure).expect("a folder window").scene;
        assert!(!scene.has_text("Вид 0") && !scene.has_hit(&Target::Item("g0-00.txt".into())));
        assert!(scene.has_hit(&Target::Item(format!("g2-{:02}.txt", 2 * columns))));
        assert_eq!(l.first_in_view(l.sections[2].top + GROUP_H + 2.0 * l.pitch, 39), 9 + 2 * columns);
        assert!(l.scroll.max > 0.0 && l.scroll.max < l.sections[2].top + GROUP_H + 30usize.div_ceil(columns) as f32 * l.pitch);
    }

    #[test]
    fn in_a_list_the_name_of_a_group_takes_a_line_and_never_the_last_of_a_column() {
        let (s, l) = gathered(&[3, 2], ViewMode::List);
        assert_eq!(l.list_rows, Some(7), "five names and two names of groups");
        assert_eq!((l.sections[0].slot, l.sections[1].slot), (0, 4));
        assert_eq!(l.tile(0, 0.0).y, l.grid.y + l.pitch, "under the name of its group");
        assert_eq!(l.tile(3, 0.0).y, l.grid.y + 5.0 * l.pitch);
        assert!(scene(&s).has_text("Вид 1"));

        // A column of twelve lines: the second group's name would be its last line, and goes over with its entries.
        let (_, l) = gathered(&[10, 5, 40], ViewMode::List);
        let rows = l.list_rows.expect("a list");
        assert_eq!(rows, 12);
        assert_eq!((l.sections[1].slot, l.sections[2].slot), (12, 18));
        let name = l.name_of(&l.sections[1], 0.0);
        assert_eq!((name.x, name.y), (l.grid.x + l.column_w + TILE_GAP, l.grid.y), "at the head of the second column");
        assert_eq!(l.tile(10, 0.0).y, l.grid.y + l.pitch);
        // The arrows cross the columns by places, and land on entries.
        assert_eq!(l.step(0, 55, Key::Right), 10, "the first entry of the group whose name is beside it");
        assert_eq!(l.step(12, 55, Key::Left), 2);
        assert_eq!(l.step(9, 55, Key::Down), 10);
        // Scrolled a column on, only the groups in view are named and built.
        let runs = l.in_view(l.column_w + TILE_GAP, 55);
        assert_eq!(runs.first().map(|run| run.start), Some(10));
    }

    #[test]
    fn a_wall_in_groups_keeps_room_for_their_names() {
        let (s, l) = gathered(&[5, 9], ViewMode::Mosaic);
        let wall = l.wall.as_ref().expect("a wall");
        assert_eq!(wall.tops.len(), 2);
        assert_eq!(l.sections[1].top, wall.tops[1]);
        assert!(l.tile(5, 0.0).y >= l.grid.y + wall.tops[1] + GROUP_H, "the second group's tiles are below its name");
        assert!(scene(&s).has_text("Вид 1"));
        assert_eq!(l.start_of(5), wall.tops[1]);
    }

    #[test]
    fn a_list_runs_down_a_column_and_on_into_the_next() {
        let (_, l) = listed(30);
        let rows = l.list_rows.expect("a list");
        assert!(rows < 30 && l.columns >= 3, "{rows} to a column, {} columns in view", l.columns);
        let (first, second, next) = (l.tile(0, 0.0), l.tile(1, 0.0), l.tile(rows, 0.0));
        assert_eq!((second.x, second.y), (first.x, first.y + l.pitch), "the second name stands under the first");
        assert_eq!((next.y, next.x), (first.y, first.x + l.column_w + TILE_GAP), "a full column is followed by the next, from its top");
        assert_eq!(l.scroll.max, 0.0, "thirty names fit side by side");
        // A few names make one short column, and a window no taller than they need.
        let (_, few) = listed(4);
        assert_eq!(few.list_rows, Some(4));
        assert!(few.rect.h < l.rect.h);
    }

    #[test]
    fn a_long_list_scrolls_sideways_and_builds_only_the_columns_in_view() {
        let (mut s, l) = listed(400);
        let rows = l.list_rows.expect("a list");
        assert!(l.scroll.max > 0.0 && l.scroll.page == l.grid.w);
        let first = scene(&s);
        let shown = |sc: &crate::scene::Scene, n: usize| sc.has_hit(&Target::Item(format!("Файл {n:02}.txt")));
        assert!(shown(&first, 0) && shown(&first, rows * l.columns - 1) && !shown(&first, rows * (l.columns + 1)));
        // The bar lies under the columns, longer than it is thick: it is dragged sideways.
        let bar = first.hits.iter().find(|hit| hit.target == Target::ScrollBar(Surface::Flyout)).expect("a scroll bar");
        assert!(bar.rect.w > bar.rect.h && bar.rect.y >= l.grid.bottom());
        // Scrolled two columns on, the first column is gone and the names keep their lines.
        let stride = l.column_w + TILE_GAP;
        s.open.as_mut().expect("open").scroll = 2.0 * stride;
        let scrolled = scene(&s);
        assert!(!shown(&scrolled, 0) && shown(&scrolled, 2 * rows));
        assert_eq!(l.tile(2 * rows, 2.0 * stride), l.tile(0, 0.0));
        assert_eq!(l.scroll_showing(rows * (l.columns + 2), 0.0), 3.0 * stride, "just far enough to bring the column in");
        assert_eq!(l.first_in_view(2.0 * stride, 400), 2 * rows);
    }

    #[test]
    fn in_a_list_the_arrows_walk_down_a_column_and_across_to_the_next() {
        let (_, l) = listed(400);
        let rows = l.list_rows.expect("a list");
        let step = |from: usize, key: Key| l.step(from, 400, key);
        assert_eq!((step(0, Key::Down), step(1, Key::Up), step(0, Key::Up)), (1, 0, 0));
        assert_eq!(
            (step(rows - 1, Key::Down), step(rows, Key::Up)),
            (rows, rows - 1),
            "off the foot of a column onto the head of the next"
        );
        assert_eq!((step(3, Key::Right), step(rows + 3, Key::Left), step(3, Key::Left)), (rows + 3, 3, 3));
        assert_eq!(step(0, Key::PageDown), rows * l.columns);
        assert_eq!((step(5, Key::Home), step(5, Key::End)), (0, 399));
        // From the column before the last, right lands on the last name when the last
        // column is too short to have that line; from the last column it stays.
        let last_head = (399 / rows) * rows;
        assert_eq!(step(last_head - 1, Key::Right), 399);
        assert_eq!(step(399, Key::Right), 399);
    }

    fn scene(s: &AppState) -> crate::scene::Scene {
        build(s, &MonoMeasure).expect("a folder is open").scene
    }

    #[test]
    fn nothing_is_shown_while_no_folder_is_open() {
        let mut s = state(files(3), &[]);
        s.open = None;
        assert!(build(&s, &MonoMeasure).is_none());
    }

    #[test]
    fn the_window_hangs_under_its_tab_below_the_panel() {
        let s = state(files(6), &[]);
        let l = layout(&s, &MonoMeasure).expect("open");
        let pl = panel::layout(&s, &MonoMeasure);
        let tab = pl.tab_rect(TabId(1), 0.0).expect("tab");
        assert_eq!(l.rect.x, tab.x);
        assert_eq!(l.rect.y, 48.0 + PANEL_GAP);
        assert_eq!(l.rect.w, MIN_WIDTH);
        assert_eq!(l.columns, 4);
    }

    #[test]
    fn a_full_folder_opens_wide_and_scrolls() {
        let s = state(files(40), &[]);
        let l = layout(&s, &MonoMeasure).expect("open");
        assert_eq!(l.rect.w, WIDE_MIN_WIDTH);
        assert_eq!(l.columns, 6);
        assert_eq!(l.grid.h, GRID_MAX_H);
        assert_eq!(l.scroll.max, grid_height(40, 6, TILE_H) - GRID_MAX_H);
    }

    #[test]
    fn only_tiles_near_the_viewport_are_built() {
        let mut s = state(files(600), &[]);
        let all = scene(&s);
        let tiles = |sc: &crate::scene::Scene| sc.hits.iter().filter(|h| matches!(h.target, Target::Item(_))).count();
        assert_eq!(tiles(&all), 30, "six columns by the five rows that fit");
        assert!(all.has_hit(&Target::Item("Файл 00.txt".into())));

        s.open.as_mut().expect("open").scroll = 3.0 * (TILE_H + TILE_GAP);
        let scrolled = scene(&s);
        assert!(!scrolled.has_hit(&Target::Item("Файл 00.txt".into())));
        assert!(scrolled.has_hit(&Target::Item("Файл 18.txt".into())));
    }

    #[test]
    fn an_empty_folder_says_so() {
        assert!(scene(&state(vec![], &[])).has_text("Папка пуста"));
    }

    #[test]
    fn a_failed_listing_shows_the_reason() {
        let mut s = state(vec![], &[]);
        s.open.as_mut().expect("open").listing = Listing::Failed(crate::state::Failure::Denied);
        assert!(scene(&s).has_text("Нет доступа: объект защищён или занят другой программой"));
    }

    #[test]
    fn the_header_counts_the_entries_and_offers_a_new_folder() {
        let sc = scene(&state(files(4), &[]));
        assert!(sc.has_text("4 объекта"));
        assert!(sc.has_text("Работа"));
        assert!(sc.has_hit(&Target::NewFolder));
        assert!(!sc.has_hit(&Target::Back), "there is nowhere to go back to at the top level");
    }

    #[test]
    fn a_nested_folder_gets_a_back_button_and_clickable_ancestors() {
        let sc = scene(&state(files(2), &["Архив", "2025"]));
        assert!(sc.has_hit(&Target::Back));
        assert!(sc.has_hit(&Target::Crumb(0)) && sc.has_hit(&Target::Crumb(1)));
        // The level one is in can be rested on, for the whole path to be said, and is not
        // drawn as something to press.
        assert!(sc.has_hit(&Target::Crumb(2)) && sc.has_hit(&Target::CopyPath));
        let pressable = |target: Target| sc.nodes.iter().any(|n| n.key.target == target && matches!(n.paint, Paint::Fill { .. }));
        assert!(pressable(Target::Crumb(1)) && !pressable(Target::Crumb(2)), "the current level is not a link");
        assert!(sc.has_text("2025"));
    }

    #[test]
    fn deep_paths_collapse_into_a_dots_button() {
        let sc = scene(&state(files(2), &["A", "B", "C", "D"]));
        assert!(sc.has_hit(&Target::CrumbDots));
        assert!(sc.has_hit(&Target::Crumb(3)));
        assert!(!sc.has_hit(&Target::Crumb(0)));
    }

    #[test]
    fn long_names_in_the_path_give_way_and_the_folder_one_is_in_keeps_its_place() {
        let long = "Очень длинное название вложенной папки";
        let sc = scene(&state(files(2), &[long, long]));
        let search = sc.hit_rect(&Target::SearchButton);
        let parent = sc.hit_rect(&Target::Crumb(1));
        assert!(parent.w > 30.0 && parent.right() < search.x, "the folder above is cut short, not cut out");
        // The name of the folder one is in is the bold one: it has room, and ends before the buttons.
        let current =
            sc.nodes.iter().find(|n| matches!(&n.paint, Paint::Text { text, style, .. } if text == long && *style == CRUMB_CURRENT));
        let current = current.expect("the folder one is in").rect;
        // In the narrowest window, with every button in the header, it still has room to be read.
        assert!(current.w >= 56.0, "{current:?}");
        assert!(current.right() <= search.x - CRUMB_END + 12.0, "it does not run into the buttons: {current:?} {search:?}");
        // The arrows between the names stay clear of the buttons as well.
        let arrows = sc.nodes.iter().filter(|n| matches!(n.paint, Paint::Icon { icon: Icon::Right, .. }));
        assert!(arrows.map(|n| n.rect.right()).all(|right| right < search.x - CRUMB_END));
    }

    #[test]
    fn every_tile_has_a_more_button_that_belongs_to_it() {
        let sc = scene(&state(files(2), &[]));
        let more = sc.hits.iter().find(|h| h.target == Target::ItemMore("Файл 00.txt".into())).expect("more button");
        assert_eq!(more.parent, Some(Target::Item("Файл 00.txt".into())));
    }

    #[test]
    fn renaming_replaces_the_tile_with_a_text_field() {
        let mut s = state(files(2), &[]);
        s.open.as_mut().expect("open").rename = Some(Rename { name: "Файл 01.txt".into(), value: "Новое".into(), error: false });
        let sc = scene(&s);
        assert_eq!(sc.edit.as_ref().map(|e| e.text.as_str()), Some("Новое"));
        assert!(!sc.has_hit(&Target::Item("Файл 01.txt".into())));
        assert!(sc.has_hit(&Target::Item("Файл 00.txt".into())));
    }

    #[test]
    fn a_refused_name_explains_itself_and_shakes() {
        let mut s = state(files(2), &[]);
        s.open.as_mut().expect("open").rename = Some(Rename { name: "Файл 01.txt".into(), value: "a/b".into(), error: true });
        let sc = scene(&s);
        assert!(sc.has_text("Нельзя: \\ / : * ? \" < > |"));
        assert!(sc.groups.iter().any(|g| g.fx == Some(Fx::Shake)));
    }

    #[test]
    fn while_moving_only_other_folders_can_be_entered() {
        let mut s = state(vec![entry("Архив", EntryKind::Dir), entry("Фото", EntryKind::Dir), entry("a.txt", EntryKind::File)], &[]);
        s.moving = Some(MoveOp { dir: "C:\\Работа".into(), names: vec!["Архив".into()] });
        let sc = scene(&s);
        assert!(!sc.has_hit(&Target::Item("Архив".into())), "the folder being moved");
        assert!(sc.has_hit(&Target::Item("Фото".into())));
        assert!(!sc.has_hit(&Target::Item("a.txt".into())), "files are not destinations");
        assert!(!sc.has_hit(&Target::ItemMore("Фото".into())));
        assert!(sc.has_text("Куда переместить «Архив»?"));
        assert!(sc.has_text("Уже здесь") && !sc.has_hit(&Target::MoveHere));
        assert!(sc.has_hit(&Target::MoveCancel));
    }

    #[test]
    fn a_valid_destination_enables_the_drop_button() {
        let mut s = state(files(1), &["Фото"]);
        s.moving = Some(MoveOp { dir: "C:\\Работа".into(), names: vec!["a.txt".into()] });
        let sc = scene(&s);
        assert!(sc.has_text("Сюда") && sc.has_hit(&Target::MoveHere));
    }

    #[test]
    fn a_folder_cannot_be_dropped_into_itself() {
        let mut s = state(files(1), &["Архив", "2025"]);
        s.moving = Some(MoveOp { dir: "C:\\Работа".into(), names: vec!["Архив".into()] });
        let sc = scene(&s);
        assert!(sc.has_text("Нельзя в себя") && !sc.has_hit(&Target::MoveHere));
    }

    #[test]
    fn the_delete_question_covers_the_window_and_names_the_item() {
        let mut s = state(vec![entry("Steam.lnk", EntryKind::File)], &[]);
        s.open.as_mut().expect("open").ask = Some(Ask { names: vec!["Steam.lnk".into()], dont_ask: false });
        let frame = build(&s, &MonoMeasure).expect("open");
        let sc = &frame.scene;
        assert!(sc.has_text("Удалить «Steam»?"));
        assert!(sc.has_hit(&Target::AskConfirm) && sc.has_hit(&Target::AskCancel) && sc.has_hit(&Target::AskDontAsk));
        let tile = sc.hit_rect(&Target::Item("Steam.lnk".into()));
        let over_tile = crate::geom::Point::new(tile.x + 5.0, tile.y + 5.0);
        assert_ne!(sc.hit_at(over_tile).map(|h| &h.target), Some(&Target::Item("Steam.lnk".into())), "the scrim blocks the grid");
        assert!(frame.rect.h >= 198.0, "the window grows to fit the dialog");
    }

    #[test]
    fn a_window_near_the_right_edge_hugs_its_tab_from_the_right() {
        let folders = (0..7)
            .map(|n| FolderConfig {
                path: format!("C:\\f{n}").into(),
                title: format!("Длинная папка {n}"),
                icon: None,
                pinned: true,
                id: None,
                picture: None,
                query: None,
            })
            .collect();
        let mut s = AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru);
        s.open = state(files(3), &[]).open.map(|o| OpenFolder { tab: TabId(6), ..o });
        let l = layout(&s, &MonoMeasure).expect("open");
        let tab = panel::layout(&s, &MonoMeasure).tab_rect(TabId(6), 0.0).expect("tab");
        assert!(s.screen.w - tab.x < 620.0, "the tab is close to the right edge");
        assert_eq!(l.rect.right(), tab.right());
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use crate::config::{Config, FolderConfig};
    use crate::i18n::Lang;
    use crate::model::{EntryKind, TabId};
    use crate::scene::testing::MonoMeasure;
    use crate::state::Search;

    fn searching(query: &str, found: Option<Vec<Entry>>) -> AppState {
        let folders = vec![FolderConfig {
            path: "C:\\Работа".into(),
            title: "Работа".into(),
            icon: None,
            pinned: true,
            id: None,
            picture: None,
            query: None,
        }];
        let mut s = AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru);
        let tab = TabId(0);
        let inside = vec![Entry { name: "Заметки.txt".into(), ..Entry::default() }];
        s.open = Some(OpenFolder {
            tab,
            rel: Vec::new(),
            listing: Listing::Ready(inside),
            total: 1,
            scroll: 0.0,
            rename: None,
            ask: None,
            flash: None,
            dying: Vec::new(),
            selected: Vec::new(),
            anchor: None,
            sizing: Default::default(),
            panes: Vec::new(),
            over_pane: None,
            groups: Vec::new(),
            search: Some(Search { query: query.into(), typing: false, found, keep: 0, groups: Vec::new(), pending: false }),
            expected: 0,
            cursor: None,
            pending_cursor: None,
            pending_rename: None,
            generation: 1,
        });
        s
    }

    fn scene(s: &AppState) -> crate::scene::Scene {
        build(s, &MonoMeasure).expect("a folder window").scene
    }

    #[test]
    fn what_a_search_finds_is_a_table_in_the_list_too() {
        let mut s = searching("отчёт", Some(vec![Entry { name: "2024\\Отчёт.docx".into(), ..Entry::default() }]));
        s.behavior.view = ViewMode::List;
        let l = layout(&s, &MonoMeasure).expect("open");
        assert_eq!((l.list_rows, l.columns), (None, 1));
        assert!(scene(&s).has_text("2024\\Отчёт.docx"), "named with the folder it lies in");
    }

    #[test]
    fn the_header_offers_search_sorting_and_a_new_folder() {
        let mut s = searching("", None);
        if let Some(open) = &mut s.open {
            open.search = None;
        }
        let scene = scene(&s);
        for target in [Target::SearchButton, Target::SortButton, Target::NewFolder] {
            assert!(scene.has_hit(&target), "{target:?}");
        }
        assert!(scene.has_text("1 объект") && scene.has_text("Заметки.txt"));
    }

    #[test]
    fn a_search_under_way_says_so_and_one_that_found_nothing_says_that() {
        assert!(scene(&searching("отч", None)).has_text("Ищем…"));
        let nothing = scene(&searching("отч", Some(Vec::new())));
        assert!(nothing.has_text("Ничего не найдено") && !nothing.has_text("Заметки.txt"));
        assert!(nothing.has_hit(&Target::SearchClear) && !nothing.has_hit(&Target::Back));
    }

    #[test]
    fn what_was_found_is_shown_by_name_with_the_folder_it_lies_in() {
        let found = vec![
            Entry { name: "Архив\\2024\\Отчёт.docx".into(), ..Entry::default() },
            Entry { name: "Отчёты".into(), kind: EntryKind::Dir, ..Entry::default() },
        ];
        let scene = scene(&searching("отч", Some(found)));
        assert!(scene.has_text("Отчёт.docx") && scene.has_text("Архив\\2024") && scene.has_text("Отчёты"));
        assert!(scene.has_text("2 объекта") && !scene.has_text("Заметки.txt"));
        assert!(scene.has_hit(&Target::Item("Архив\\2024\\Отчёт.docx".into())));
    }

    #[test]
    fn pictures_and_videos_ask_for_a_picture_of_themselves_unless_that_is_switched_off() {
        let thumbs = |s: &AppState| {
            let scene = scene(s);
            let wanted = |node: &&crate::scene::Node| matches!(&node.paint, Paint::FileIcon { thumb: true, .. });
            scene.nodes.iter().filter(wanted).count()
        };
        let mut s = searching("", None);
        if let Some(open) = &mut s.open {
            open.search = None;
            let named = |name: &str| Entry { name: name.into(), ..Entry::default() };
            open.listing = Listing::Ready(vec![named("кот.gif"), named("клип.MP4"), named("фото.jpeg"), named("текст.txt")]);
        }
        assert_eq!(thumbs(&s), 3);
        // An upright picture fills its square: the square has to be inside the tile.
        let scene = build(&s, &MonoMeasure).expect("flyout").scene;
        let tiles = || scene.hits.iter().filter(|hit| matches!(hit.target, Target::Item(_))).map(|hit| hit.rect);
        let inside = |r: Rect| {
            tiles().any(|tile| r.y >= tile.y + PICTURE_TOP && r.bottom() <= tile.y + 48.0 && r.x >= tile.x && r.right() <= tile.right())
        };
        let mut pictures = scene.nodes.iter().filter(|n| matches!(&n.paint, Paint::FileIcon { thumb: true, .. }));
        assert!(pictures.all(|n| inside(n.rect)), "clear of the tile's top edge and of the name");
        s.behavior.thumbnails = false;
        assert_eq!(thumbs(&s), 0);
    }
}
